//! FRONTIER-2 turn 4, lane A (batch `frontier2-a7`): the group task allocators `CTaskAllocatorKillOnFoot` (0x69BCA0),
//! `CTaskAllocatorPlayerCommandAttack` (0x69C4D0) and `CTaskAllocatorKillThreatsDriveby` (0x69CC30) with the
//! `CPedList` helpers they reach, ported from the 1.0 US bytes (gta-reversed read as an aid; where it differs the
//! bytes win, noted per function).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use crate::bindings::vector3_fill_n;
use crate::bindings::gang_drive_by_dtor;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{
    point_list_empty_b,
    compute_closest_peds_o, group_intel_flush_tasks, kill_ped_group_on_foot_ctor, kill_ped_group_on_foot_dtor,
    pgi_set_task, run_timed_anim_ctor2,
};
use crate::common::*;
use crate::frontier_a_t3::{kill_then_look_about, set_response};
use sa_core::bindings::task_new;
use sa_core::crt::rand_at;
use sa_math::fpu::{fbits, ftol32};
use crate::bindings::{go_to_point_fine_ctor_b, ped_replace_weapon_when_exiting_vehicle};
use sa_world::bindings::{follow_node_route_ctor, fx_kill, ped_audio_turn_off_jet_pack};
use crate::bindings::history_get_current_event;
use sa_core::bindings::{ped_get_bone_position, tm_get_active_task};
use sa_world::bindings::{acquaintance_get, get_ped_flag, ped_groups_get_peds_group, vector_magnitude_sqr, vector_sub};
use sa_core::bindings::vector_normalise;
use crate::bindings::find_cover_points_behind_box_b;
use sa_world::bindings::object_can_be_used_to_take_cover_behind;
use sa_world::bindings::{
    crt_printf, dtor_6389f0 as sequence_dtor, gang_drive_by_ctor, interesting_events_add, kill_ped_on_foot_ctor, leave_car_ctor,
    membership_get_leader, membership_get_member, sequence_add_task, sequence_ctor, stand_still_ctor,
    tm_find_task_by_type, weapon_is_type_melee,
};
use sa_world::world::common::{entity_pos, ped_active_weapon};
use crate::views::{TaskAllocatorKillThreatsDriveby, TaskComplexTrackEntity, TaskSimpleJetPack};
use sa_core::view::View;
use sa_core::timer::TIME_MS;
use sa_world::views::Ped;
use crate::views::{TaskAllocatorKillOnFoot, TaskAllocatorPlayerCommandAttack};
use crate::views::PedList;
use crate::views::PedIntelligence;
use crate::views::PedGroupIntelligence;
use sa_world::views::PedFlags;
use sa_core::mvpb_app::INTERESTING_EVENTS;
use crate::globals::ROUTE_HEIGHT_CHANGE;

orig! {
    /// `CPedList::Empty()` (0x699DB0)
    fn ped_list_empty_o(l: GPtr<u8>) -> u32 = thiscall 0x699DB0 => ped_list_empty;
    /// `CPedList::BuildListOfPedsOfPedType(int32)` (0x69A3B0, `ret 4`)
    fn ped_list_build_of_ped_type(l: GPtr<u8>, ty: i32) -> u32 = thiscall 0x69A3B0 => ped_list_build_list_of_peds_of_ped_type;
    /// `CPedList::BuildListFromGroup_NoLeader(CPedGroupMembership&)` (0x699DD0, `ret 4`)
    fn ped_list_build_from_group_no_leader(l: GPtr<u8>, m: GPtr<u8>) -> u32 = thiscall 0x699DD0 => crate::group_list_loops::ped_list_build_list_from_group_no_leader;
    /// `CPedList::RemovePedsThatDontListenToPlayer()` (0x69A420)
    fn ped_list_remove_peds_that_dont_listen(l: GPtr<u8>) -> u32 = thiscall 0x69A420 => crate::group_list_loops::ped_list_remove_peds_that_dont_listen_to_player;
    /// `CPedList::RemovePedsAttackingPedType(int32)` (0x69A450, `ret 4`)
    fn ped_list_remove_peds_attacking(l: GPtr<u8>, ty: u32) -> u32 = thiscall 0x69A450 => crate::group_list_loops::ped_list_remove_peds_attacking_ped_type;
    /// `CPedList::ExtractPedsWithGuns(CPedList&)` (0x69A4C0, `ret 4`)
    fn ped_list_extract_peds_with_guns(l: GPtr<u8>, from: GPtr<u8>) -> u32 = thiscall 0x69A4C0 => crate::group_list_loops::ped_list_extract_peds_with_guns;
    /// `CFormation::FindCoverPoints(CVector pos, float radius)` (0x69B860, cdecl, the vector by value)
    fn formation_find_cover_points_o(x: u32, y: u32, z: u32, radius: f32) = cdecl 0x69B860 => formation_find_cover_points;
    /// `CFormation::DistributeDestinations_CoverPoints(CPedList&, CVector pos)` (0x69B5B0, cdecl, the vector by value)
    fn formation_distribute_cover_points(l: GPtr<u8>, x: u32, y: u32, z: u32) = cdecl 0x69B5B0 => formation_distribute_destinations_cover_points;
    /// `CFormation::DistributeDestinations_PedsToAttack(CPedList&)` (0x69B700, cdecl)
    fn formation_distribute_peds_to_attack(l: GPtr<u8>) = cdecl 0x69B700 => formation_distribute_destinations_peds_to_attack;
    /// `CFormation::ReturnTargetPedForPed(CPed*, int32* out)` (0x699F50, cdecl)
    fn formation_return_target_ped_for_ped(ped: u32, out: GPtr<u8>) -> u32 = cdecl 0x699F50 => crate::group_list_loops::formation_return_target_ped_for_ped;
    /// `CPedGroupIntelligence::GetTask(CPed*, CPedTaskPair*)` (0x5F7660, `ret 8`)
    fn pgi_get_task(i: GPtr<u8>, ped: GPtr<u8>, pairs: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F7660 => crate::views::PedGroupIntelligence::get_task_port;
    /// `CTaskAllocatorAttack::AllocateTasks(CPedGroupIntelligence*)` (0x69C3F0, `ret 4`)
    fn allocator_attack_allocate_tasks(t: GPtr<u8>, intel: GPtr<u8>) = thiscall 0x69C3F0 => crate::frontier_a::allocator_attack_allocate_tasks;
    /// task virtual +0x10 (`GetTaskType`)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

/// `CFormation::m_DestinationPeds` (0xC1A458, a `CPedList`)
const DESTINATION_PEDS: usize = 0xC1A458;

/// `CPedList::Empty()` (0x699DB0, its first store in the protection stub 0x407E60): count 0 and the 30 entries
/// cleared; EAX = 0 (the `rep stosd` value).
#[hook(addr = 0x699DB0, conv = thiscall, name = "CPedList::Empty", expect = "57 90 E9 A9 E0 D6 FF", this = "CPedList",
       route = "L2", hazards = "none")]
pub fn ped_list_empty(this: GPtr<u8>) -> u32 {
    let ped_list = PedList::from(this);
    ped_list.count().write(0);
    for i in 0..30 {
        ped_list.peds().at(i as usize).clear();
    }
    0
}

/// `CPedList::BuildListOfPedsOfPedType(int32 type)` (0x69A3B0, `ret 4`): count 0; the ped pool (0xB74490) walked
/// from its last slot down, every live ped (flag bit 7 clear, a non-null address) of the type (+0x598) added while
/// the count is below 30; the entries after the count cleared. EAX: 0 after the clearing, else the count (30).
#[hook(addr = 0x69A3B0, conv = thiscall, name = "CPedList::BuildListOfPedsOfPedType", expect = "C7 01 00 00 00 00 57",
       this = "CPedList", route = "L2", hazards = "none")]
pub fn ped_list_build_list_of_peds_of_ped_type(this: GPtr<u8>, ty: i32) -> u32 {
    let ped_list = PedList::from(this);
    ped_list.count().write(0);
    let pool = g::<GPtr<u8>>(0xB74490).read();
    let mut i = rd::<u32>(pool, 8);
    while i != 0 {
        i -= 1;
        if rd::<u8>(rd::<GPtr<u8>>(pool, 4), i as isize) & 0x80 != 0 {
            continue;
        }
        let p = rd::<u32>(pool, 0).wrapping_add(i.wrapping_mul(0x7C4));
        if p == 0 || rd::<i32>(GPtr::from_addr(p as usize), 0x598) != ty {
            continue;
        }
        let n = ped_list.count().read() as i32;
        if n < 0x1E {
            wr::<u32>(this, 4 + n as isize * 4, p);
            ped_list.count().write((n + 1) as u32);
        }
    }
    let n = ped_list.count().read() as i32;
    if n >= 0x1E {
        return n as u32;
    }
    for k in n..0x1E {
        wr::<u32>(this, 4 + k as isize * 4, 0);
    }
    0
}

/// A member whose current group task (the +0xC pairs) is one of these keeps it: the gun control, gang drive-by and
/// kill-on-foot variants 0x3FC / 0x3FE / 0x3FF / 0x400 / 0x402, 0x404 / 0x405, the arrest 0x44D and the group kill
/// 0x5DE (the jump tables at 0x69C220 / 0x69C230).
fn keeps_task(intel: GPtr<u8>, ped: GPtr<u8>) -> bool {
    let t = pgi_get_task(intel, ped, intel.byte_add(0xC));
    !t.is_null() && matches!(v_task_type(t), 0x3FC | 0x3FE | 0x3FF | 0x400 | 0x402 | 0x404 | 0x405 | 0x44D | 0x5DE)
}

/// `new CTaskComplexLeaveCar(vehicle, 0, 0, true, false)` added to the sequence when the ped is in a vehicle (+0x46C
/// bit 8, +0x58C).
fn leave_car_first(seq: GPtr<u8>, ped: Ped) {
    if ped.ped_flags().read().bits() & 0x100 == 0 || !ped.vehicle().is_some() {
        return;
    }
    let t = task_new(0x34);
    let t = if t.is_null() { GPtr::NULL } else { leave_car_ctor(t, ped.vehicle().get().ptr(), 0, 0, 1, 0) };
    sequence_add_task(seq, t);
}

/// `new CTaskComplexKillPedGroupOnFoot(gid, target)` (null on a failed `new`).
fn new_kill_group(gid: i32, target: GPtr<u8>) -> GPtr<u8> {
    let t = task_new(0x14);
    if t.is_null() { GPtr::NULL } else { kill_ped_group_on_foot_ctor(t, gid, target) }
}

/// `new CTaskComplexKillPedOnFoot(target, -1, 0, 0, 0, flag)` (null on a failed `new`).
fn new_kill_on_foot(target: GPtr<u8>, flag: u32) -> GPtr<u8> {
    let t = task_new(0x38);
    if t.is_null() { GPtr::NULL } else { kill_ped_on_foot_ctor(t, target, -1, 0, 0, 0, flag) }
}

/// A stack `CTaskComplexSequence`, built by `fill` and destroyed after `use_it`.
fn with_sequence(fill: impl FnOnce(GPtr<u8>), use_it: impl FnOnce(GPtr<u8>)) {
    let mut seq = [0u32; 0x10];
    let sp: GPtr<u8> = GPtr::from_raw(seq.as_mut_ptr()).cast();
    sequence_ctor(sp);
    fill(sp);
    use_it(sp);
    sequence_dtor(sp);
}

#[hook]
impl TaskAllocatorKillOnFoot {
    /// `CTaskAllocatorKillOnFoot::AllocateTasks(CPedGroupIntelligence*)` (0x69BCA0, `ret 4`; SEH frame for the stack
    /// tasks). The group's members without the leader (those that do not listen to a player leader removed). When the
    /// flag byte 0xC1A554 is set, or the target (+4) exists and does not hold a melee weapon: the members with guns get
    /// cover points around the target (radius 30) and, unless they keep their task, a sequence (leave car; then the group
    /// kill of group +8 or, with group -1, kill-on-foot flag 2 and a `LookAbout` for `1000 - _ftol(frac * -1000)` ms) as
    /// their event response. Then every member (the gunmen again included), unless it keeps its task, gets a sequence
    /// (leave car; the group kill, or kill-on-foot flag 1) through `SetTask` on the +0xC pairs. gta-reversed leaves out
    /// the flag byte and sets the second list's sequence as an event response.
    #[hook(addr = 0x69BCA0, conv = thiscall, name = "CTaskAllocatorKillOnFoot::AllocateTasks", expect = "6A FF 68 03 7C 84 00",
           route = "L2", hazards = "heap-writes", recs = "police-gang",
           note = "the stack lists and tasks are Rust buffers; the SEH frame is not reproduced")]
    pub fn allocate_tasks(self, intel: GPtr<u8>) {
        let ped_group_intelligence = PedGroupIntelligence::from(intel);
        let mut guns = [0u32; 0x1F];
        let mut members = [0u32; 0x1F];
        let mut points = [0u32; 0x49];
        let gp: GPtr<u8> = GPtr::from_raw(guns.as_mut_ptr()).cast();
        let mp: GPtr<u8> = GPtr::from_raw(members.as_mut_ptr()).cast();
        ped_list_empty_o(gp);
        ped_list_empty_o(mp);
        point_list_empty_b(GPtr::from_raw(points.as_mut_ptr()).cast());
        let membership = || GPtr::<u8>::from(ped_group_intelligence.ped_group().read()).byte_add(8);
        ped_list_build_from_group_no_leader(mp, membership());
        if !membership_get_leader(membership()).is_null() && ped_is_player(membership_get_leader(membership())) != 0 {
            ped_list_remove_peds_that_dont_listen(mp);
        }
        let target = GPtr::<u8>::from(self.target().read());
        if g::<u8>(0xC1A554).read() != 0 || (!target.is_null() && weapon_is_type_melee(ped_active_weapon(target)) == 0) {
            ped_list_extract_peds_with_guns(gp, mp);
            let p = entity_pos(GPtr::<u8>::from(self.target().read()));
            formation_find_cover_points_o(rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8), 30.0);
            let p = entity_pos(GPtr::<u8>::from(self.target().read()));
            formation_distribute_cover_points(gp, rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8));
            let mut i = 0;
            while i < rd::<i32>(gp, 0) {
                let ped = rd::<GPtr<u8>>(gp, 4 + i as isize * 4);
                if !keeps_task(intel, ped) {
                    with_sequence(|sp| self.gunman_sequence(sp, ped), |sp| set_response(intel, ped, sp));
                }
                i += 1;
            }
        }
        let mut i = 0;
        while i < rd::<i32>(mp, 0) {
            let ped = rd::<GPtr<u8>>(mp, 4 + i as isize * 4);
            if !keeps_task(intel, ped) {
                with_sequence(
                    |sp| {
                        leave_car_first(sp, ped.into());
                        let gid = self.group_target_id().read();
                        let t = if gid != -1 {
                            new_kill_group(gid, GPtr::<u8>::from(self.target().read()))
                        } else {
                            new_kill_on_foot(GPtr::<u8>::from(self.target().read()), 1)
                        };
                        sequence_add_task(sp, t);
                    },
                    |sp| pgi_set_task(intel, ped, sp, intel.byte_add(0xC), -1, 0),
                );
            }
            i += 1;
        }
    }
}

impl TaskAllocatorKillOnFoot {
    /// The gunman's sequence of 0x69BCA0 (0x69BE64..0x69BFEB).
    fn gunman_sequence(self, sp: GPtr<u8>, ped: GPtr<u8>) {
        leave_car_first(sp, ped.into());
        let gid = self.group_target_id().read();
        if gid != -1 {
            sequence_add_task(sp, new_kill_group(gid, GPtr::<u8>::from(self.target().read())));
            return;
        }
        sequence_add_task(sp, new_kill_on_foot(GPtr::<u8>::from(self.target().read()), 2));
        let t = task_new(0x34);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            let r = rand_at(0x69BF8B) & 0xFFFF;
            let v = ftol32(xi(r).fmul_m(f32::from_bits(0x3800_0000)).fmul_m(-1000.0));
            run_timed_anim_ctor2(t, 0, 9, 0x40800000, 0xC0800000, 1000u32.wrapping_sub(v as u32), 0x1A6, 0x85A18C, 0);
            wr::<u32>(t, 0, 0x85A164);
            t
        };
        sequence_add_task(sp, t);
    }
}

#[hook]
impl TaskAllocatorPlayerCommandAttack {
    /// `CTaskAllocatorPlayerCommandAttack::AllocateTasks(CPedGroupIntelligence*)` (0x69C4D0, `ret 4`). A negative ped type
    /// to attack (+0x1C): `CTaskAllocatorAttack::AllocateTasks` when there is a target (+4). Else +0x10 = now, +0x14 =
    /// 3000, +0x18 = 1; the members without the leader (those that do not listen to a player leader and those already
    /// attacking the type removed), `CFormation::m_DestinationPeds` = the peds of the type, the attackers distributed;
    /// each attacker gets, through `SetTask` on the +0xC pairs, a sequence (leave car; kill-on-foot of its formation
    /// target, flag 2; stand still 999999 ms). gta-reversed tests `IsPedTypePlayer` and uses `SetEventResponseTask`.
    #[hook(addr = 0x69C4D0, conv = thiscall, name = "CTaskAllocatorPlayerCommandAttack::AllocateTasks",
           expect = "6A FF 64 A1 00 00 00 00", route = "L2", hazards = "heap-writes,uninit-locals",
           note = "ReturnTargetPedForPed leaves the stack target unwritten when the ped has no slot (zero here)")]
    pub fn allocate_tasks(self, intel: GPtr<u8>) {
        let ped_group_intelligence = PedGroupIntelligence::from(intel);
        let mut list = [0u32; 0x1F];
        let lp: GPtr<u8> = GPtr::from_raw(list.as_mut_ptr()).cast();
        ped_list_empty_o(lp);
        if self.ped_type_to_attack().read() < 0 {
            if self.target().is_some() {
                allocator_attack_allocate_tasks(self.ptr(), intel);
            }
            return;
        }
        self.next_update_timer().start_time().write(TIME_MS.get());
        self.next_update_timer().interval().write(0xBB8);
        self.next_update_timer().started().write(true);
        let membership = || GPtr::<u8>::from(ped_group_intelligence.ped_group().read()).byte_add(8);
        ped_list_build_from_group_no_leader(lp, membership());
        if !membership_get_leader(membership()).is_null() && ped_is_player(membership_get_leader(membership())) != 0 {
            ped_list_remove_peds_that_dont_listen(lp);
        }
        ped_list_remove_peds_attacking(lp, self.ped_type_to_attack().read() as u32);
        ped_list_build_of_ped_type(g::<u8>(DESTINATION_PEDS), self.ped_type_to_attack().read());
        formation_distribute_peds_to_attack(lp);
        let mut i = 0;
        while i < rd::<i32>(lp, 0) {
            let ped = rd::<GPtr<u8>>(lp, 4 + i as isize * 4);
            with_sequence(
                |sp| {
                    leave_car_first(sp, ped.into());
                    let mut target = 0u32;
                    formation_return_target_ped_for_ped(ped.addr() as u32, GPtr::from_raw(&mut target).cast());
                    sequence_add_task(sp, new_kill_on_foot(GPtr::from_addr(target as usize), 2));
                    let t = task_new(0x20);
                    let t = if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 999_999, 1, 0, 8.0) };
                    sequence_add_task(sp, t);
                },
                |sp| pgi_set_task(intel, ped, sp, intel.byte_add(0xC), -1, 0),
            );
            i += 1;
        }
    }
}

/// Whether a member is skipped by the drive-by allocator: none, a player, or the driver of its vehicle.
fn driveby_skips(m: GPtr<u8>) -> bool {
    let ped = Ped::from(m);
    if m.is_null() || ped_is_player(m) != 0 {
        return true;
    }
    ped.ped_flags().read().contains(PedFlags::IN_VEHICLE) && GPtr::<u8>::from(ped.vehicle().get().driver().read()) == m
}

/// A stack `CTaskSimpleGangDriveBy(target, null, 60, 90, AI_ALL_DIRN, false)` set as the member's event response.
fn driveby_response(intel: GPtr<u8>, m: GPtr<u8>, target: GPtr<u8>) {
    let mut task = [0u32; 0x14];
    let tp: GPtr<u8> = GPtr::from_raw(task.as_mut_ptr()).cast();
    gang_drive_by_ctor(tp, target, GPtr::NULL, 0x42700000, 0x5A, 8, 0);
    set_response(intel, m, tp);
    gang_drive_by_dtor(tp.into());
}

#[hook]
impl TaskAllocatorKillThreatsDriveby {
    /// `CTaskAllocatorKillThreatsDriveby::AllocateTasks(CPedGroupIntelligence*)` (0x69CC30, `ret 4`): both task pair sets
    /// flushed; nothing without a threat (+4). A threat in a group (its primary task 0xF3, group id +0xC): the same group
    /// as ours prints 0x870EC0 and returns; else every member that is not a player or a driver gets, against its closest
    /// threat (`ComputeClosestPeds`), a drive-by (in a vehicle) or the group kill, then interesting event 0x18. A lone
    /// threat: a drive-by against it (in a vehicle) or the kill-on-foot / look-about sequence, then event 0x17.
    #[hook(addr = 0x69CC30, conv = thiscall, name = "CTaskAllocatorKillThreatsDriveby::AllocateTasks",
           expect = "55 8B EC 83 E4 F8 6A FF", route = "L2", hazards = "heap-writes",
           note = "the stack tasks are Rust buffers; the SEH frame is not reproduced")]
    pub fn allocate_tasks(self, intel: GPtr<u8>) {
        let ped_group_intelligence = PedGroupIntelligence::from(intel);
        group_intel_flush_tasks(intel, intel.byte_add(0xC), GPtr::NULL);
        group_intel_flush_tasks(intel, intel.byte_add(0xAC), GPtr::NULL);
        let ours = GPtr::<u8>::from(ped_group_intelligence.ped_group().read());
        let members = ours.byte_add(8);
        let threat = GPtr::<u8>::from(self.threat().read());
        if threat.is_null() {
            return;
        }
        let bg = tm_find_task_by_type(Ped::from(threat).intelligence().read().byte_add(4), 3, 0xF3);
        if bg.is_null() {
            for i in 0..8 {
                let m = membership_get_member(members, i);
                if driveby_skips(m) {
                    continue;
                }
                if Ped::from(m).ped_flags().read().bits() & 0x100 != 0 {
                    driveby_response(intel, m, GPtr::<u8>::from(self.threat().read()));
                } else {
                    kill_then_look_about(intel, m, self.ptr());
                }
            }
            interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 0x17, membership_get_leader(members));
            return;
        }
        let gid = rd::<i32>(bg, 0xC);
        let theirs = GPtr::<u8>::from_addr((0xC0_9920 + gid.wrapping_mul(0x2D4)) as u32 as usize);
        if theirs == ours {
            crt_printf(0x87_0EC0);
            return;
        }
        let mut closest = [0u32; 8];
        compute_closest_peds_o(ours, theirs, GPtr::from_raw(closest.as_mut_ptr()).cast());
        for i in 0..8 {
            let m = membership_get_member(members, i);
            if driveby_skips(m) {
                continue;
            }
            let target = GPtr::<u8>::from_addr(closest[i as usize] as usize);
            if Ped::from(m).ped_flags().read().bits() & 0x100 != 0 {
                driveby_response(intel, m, target);
            } else {
                let mut task = [0u32; 8];
                let tp: GPtr<u8> = GPtr::from_raw(task.as_mut_ptr()).cast();
                kill_ped_group_on_foot_ctor(tp, gid, target);
                set_response(intel, m, tp);
                kill_ped_group_on_foot_dtor(tp);
            }
        }
        interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 0x18, membership_get_leader(members));
    }
}

orig! {
    /// `std::vector<CVector>::insert(iterator* ret, iterator where, const CVector& val)` (0x5EDE50, `ret 12`)
    fn vector_insert(v: u32, ret: u32, at: u32, val: u32) -> u32 = thiscall 0x5EDE50 => crate::gen_bodies::g_fun_005ede50_5ede50;
    /// `std::vector<CVector>::push_back(const CVector&)` (0x5EE370, `ret 4`)
    fn vector_push_back(v: u32, val: u32) = thiscall 0x5EE370 => vector3_push_back;
}

/// `std::vector<CVector>` of the shelter displacements (0xC0986C; begin +4 = 0xC09870, end +8 = 0xC09874)
const SHELTER_DISPLACEMENTS: u32 = 0xC0986C;

/// `(end - begin) / 12` of a `std::vector<CVector>` (signed, as the `imul 0x2AAAAAAB` sequence divides).
fn vec3_count(begin: u32, end: u32) -> i32 {
    (end.wrapping_sub(begin) as i32) / 12
}

/// `FUN_005EE370`: `std::vector<CVector>::push_back(const CVector& val)` (0x5EE370, `ret 4`): with storage and the
/// size below the capacity (unsigned), `*val` is copied to the end (0x5EB340 with one element) and the end moves by 12; else
/// `insert(end, val)` (0x5EDE50, its iterator result written to the argument slot).
#[hook(addr = 0x5EE370, conv = thiscall, name = "FUN_005ee370", expect = "53 56 8B F1 57",
       route = "L2", hazards = "heap-writes")]
pub fn vector3_push_back(this: u32, val: u32) {
    let v = GPtr::<u8>::from_addr(this as usize);
    let begin = rd::<u32>(v, 4);
    let size = if begin == 0 { 0 } else { vec3_count(begin, rd::<u32>(v, 8)) };
    if begin != 0 && (size as u32) < vec3_count(begin, rd::<u32>(v, 0xC)) as u32 {
        let end = rd::<u32>(v, 8);
        vector3_fill_n(end, 1, GPtr::from_addr(val as usize));
        wr::<u32>(v, 8, end.wrapping_add(0xC));
        return;
    }
    let mut slot = val;
    vector_insert(this, GPtr::from_raw(&mut slot).addr() as u32, rd::<u32>(v, 8), val);
}

/// `CPedShelterAttractor::GetDisplacement(int32 index)` (0x5EF420, cdecl): the first time (no storage, or empty) five
/// displacements are made: a random angle `rand() * (1 / 32767) * 2pi` (stored as f32) and radius `2 * rand() *
/// (1 / 32767)` give `(cos a * r, sin a * r, 0)` (FCOS / FSIN, each stored as f32); a candidate within 1 of an earlier
/// one (squared `ez^2 + dy^2 + dx^2` below 1, the earlier one's z not offset) is drawn again; each is pushed onto the
/// vector 0xC0986C. Returns `&displacements[index]`.
#[hook(addr = 0x5EF420, conv = cdecl, name = "CPedShelterAttractor::GetDisplacement", expect = "83 EC 20 56 8B 35 70 98 C0 00",
       route = "L2", hazards = "x87-transcendental,heap-writes")]
pub fn shelter_get_displacement(index: i32) -> u32 {
    let begin = || g::<u32>(0xC09870).read();
    let filled = begin() != 0 && vec3_count(begin(), g::<u32>(0xC09874).read()) != 0;
    if !filled {
        for _ in 0..5 {
            let mut d = loop {
                let r = rand_at(0x5EF467);
                let a = xi(r).fmul_m(f32::from_bits(0x3800_0100)).fmul_m(f32::from_bits(0x40C9_0FDB)).to_f32();
                let r = rand_at(0x5EF484);
                let rad = xi(r).fmul_m(f32::from_bits(0x3800_0100));
                let rad = rad.fadd(rad);
                let dx = x(a).fcos().fmul(rad).to_f32();
                let dy = x(a).fsin().fmul(rad).to_f32();
                if !shelter_too_close(dx, dy) {
                    break [dx, dy, 0.0];
                }
            };
            vector_push_back(SHELTER_DISPLACEMENTS, GPtr::from_raw(d.as_mut_ptr()).addr() as u32);
        }
    }
    begin().wrapping_add((index as u32).wrapping_mul(12))
}

/// Whether `(x, y)` lies within 1 of a displacement already stored (0x5EF4E8..0x5EF531).
fn shelter_too_close(px: f32, py: f32) -> bool {
    let b = g::<u32>(0xC09870).read();
    let n = if b == 0 { 0 } else { vec3_count(b, g::<u32>(0xC09874).read()) };
    for i in 0..n {
        let e = GPtr::<u8>::from_addr(b.wrapping_add(i as u32 * 12) as usize);
        let dx = x(rd::<f32>(e, 0)).fsub_m(px);
        let dy = x(rd::<f32>(e, 4)).fsub_m(py);
        let ez = x(rd::<f32>(e, 8));
        let d = ez.fmul(ez).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        if !sa_math::fpu::ge_or_nan(d, x(1.0)) {
            return true;
        }
    }
    false
}

/// `CFormation::m_Peds` (0xC1A4D8, a `CPedList`: count, then 30 peds at 0xC1A4DC)
const FORMATION_PEDS: usize = 0xC1A4D8;
/// `CFormation::m_aFinalPedLinkToDestinations` (0xC1A2C0, int32[8])
const FORMATION_LINKS: usize = 0xC1A2C0;
/// `CFormation::m_Destinations` (0xC1A318, a `CPointList`: count, then 24 points at 0xC1A31C)
const FORMATION_DESTS: usize = 0xC1A318;

/// `CFormation::m_Peds = list` (31 dwords), then (with peds) every link -1; false without peds.
fn formation_take_peds(list: GPtr<u8>) -> bool {
    for k in 0..0x1F {
        g::<u32>(FORMATION_PEDS + k * 4).write(rd::<u32>(list, k as isize * 4));
    }
    if g::<u32>(FORMATION_PEDS).read() == 0 {
        return false;
    }
    for k in 0..8 {
        g::<i32>(FORMATION_LINKS + k * 4).write(-1);
    }
    true
}

/// `sqrt(dy * dy + dx * dx)` of `a - b` in 2D (`fld a.x; fsub b.x; fld a.y; fsub b.y; fld st0; fmul st1; fld st2;
/// fmul st3; faddp; fsqrt`).
fn dist2d(ax: f32, ay: f32, bx: f32, by: f32) -> sa_math::x87::X87 {
    let dx = x(ax).fsub_m(bx);
    let dy = x(ay).fsub_m(by);
    dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt()
}

/// `CFormation::DistributeDestinations_CoverPoints(const CPedList&, CVector pos)` (0x69B5B0, cdecl, the vector by
/// value): `m_Peds` = the list; with peds, every link -1 and for each destination (count re-read) the unlinked ped
/// with the best detour score `1 - (|ped - dest| + |dest - pos| - |ped - pos|) / |ped - pos|` above 0.4 (strictly;
/// peds farther from `pos` than the destination by more than 1 skipped) is linked to it (2D distances; the
/// destination's stored as f32 in the list argument's slot).
#[hook(addr = 0x69B5B0, conv = cdecl, name = "CFormation::DistributeDestinations_CoverPoints", expect = "51 56 8B 74 24 0C",
       route = "L2", hazards = "x87-transcendental,heap-writes",
       note = "FSQRT only; overwrites its list argument slot with the destination's distance")]
pub fn formation_distribute_destinations_cover_points(list: GPtr<u8>, px: u32, py: u32, _pz: u32) {
    let (px, py) = (f32::from_bits(px), f32::from_bits(py));
    if !formation_take_peds(list) {
        return;
    }
    let mut k = 0;
    while k < g::<i32>(FORMATION_DESTS).read() {
        let dest = g::<u8>(FORMATION_DESTS + 4 + k as usize * 12);
        let d_dest = dist2d(rd::<f32>(dest, 0), rd::<f32>(dest, 4), px, py).to_f32();
        let mut best_i = -1i32;
        let mut best = fbits(0x3ECCCCCD);
        let mut i = 0;
        while i < g::<i32>(FORMATION_PEDS).read() {
            if g::<i32>(FORMATION_LINKS + i as usize * 4).read() < 0 {
                let ped = g::<GPtr<u8>>(FORMATION_PEDS + 4 + i as usize * 4).read();
                let pp = entity_pos(ped);
                let d_ped = dist2d(rd::<f32>(pp, 0), rd::<f32>(pp, 4), px, py);
                if !x(1.0).fadd(d_ped).fcom(x(d_dest)).test_any(1) {
                    let pp = entity_pos(ped);
                    let d = dist2d(rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(dest, 0), rd::<f32>(dest, 4));
                    let score = x(1.0).fsub(d.fadd_m(d_dest).fsub(d_ped).fdiv(d_ped));
                    if !score.fcom(x(best)).test_any(0x41) {
                        best = score.to_f32();
                        best_i = i;
                    }
                }
            }
            i += 1;
        }
        if best_i >= 0 {
            g::<i32>(FORMATION_LINKS + best_i as usize * 4).write(k);
        }
        k += 1;
    }
}

/// `CFormation::DistributeDestinations_PedsToAttack(const CPedList&)` (0x69B700, cdecl): `m_Peds` = the list; with
/// peds, every link -1, each of the `m_DestinationPeds` targets may take `max(_ftol(ceil(count / targets)), 2)` peds;
/// then `count` times the closest (2D, strictly) pair of an unlinked ped of the list and a target with room is linked
/// and the target's room decremented. The best pair is not reset between rounds and starts from one uninitialised
/// stack slot (as both the ped and the target index; zero here); a round without a pair links them again.
#[hook(addr = 0x69B700, conv = cdecl, name = "CFormation::DistributeDestinations_PedsToAttack", expect = "81 EC 84 00 00 00",
       route = "L2", hazards = "x87-transcendental,heap-writes,uninit-locals",
       note = "FSQRT only; the first round's best pair is an uninitialised stack slot")]
pub fn formation_distribute_destinations_peds_to_attack(list: GPtr<u8>) {
    let ped_list = PedList::from(list);
    if !formation_take_peds(list) {
        return;
    }
    let n_t = g::<i32>(DESTINATION_PEDS).read();
    let q = xi(ped_list.count().read() as i32).fdiv(xi(n_t)).to_f64();
    let mut per = ftol32(sa_math::x87::X87::from_f64_exact(sa_world::bindings::crt_ceil(q)));
    if per < 2 {
        per = 2;
    }
    let mut room = [0i32; 0x1E];
    for r in room.iter_mut().take(n_t.max(0) as usize) {
        *r = per;
    }
    let mut best_i = 0i32;
    let mut best_t = best_i;
    let mut j = 0;
    while j < ped_list.count().read() as i32 {
        let mut best = fbits(0x497423FE);
        let mut i = 0;
        while i < ped_list.count().read() as i32 {
            if g::<i32>(FORMATION_LINKS + i as usize * 4).read() < 0 {
                let mut t = 0;
                while t < g::<i32>(DESTINATION_PEDS).read() {
                    if room.get(t as usize).copied().unwrap_or(0) > 0 {
                        let tp = entity_pos(g::<GPtr<u8>>(DESTINATION_PEDS + 4 + t as usize * 4).read());
                        let pp = entity_pos(rd::<GPtr<u8>>(list, 4 + i as isize * 4));
                        let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(tp, 0));
                        let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(tp, 4));
                        let d = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
                        if !d.fcom(x(best)).test_parity(5) {
                            best = d.to_f32();
                            best_i = i;
                            best_t = t;
                        }
                    }
                    t += 1;
                }
            }
            i += 1;
        }
        g::<i32>(FORMATION_LINKS.wrapping_add((best_i as usize).wrapping_mul(4))).write(best_t);
        if let Some(r) = room.get_mut(best_t as usize) {
            *r -= 1;
        }
        j += 1;
    }
}

/// `CFormation::FindCoverPoints(CVector pos, float radius)` (0x69B860, cdecl, the vector by value): no destinations,
/// the six dwords at 0xC1A43C cleared. Every vehicle in the pool (from the last slot down) without +0x590, slower
/// than 0.005 (3D, `(x^2 + y^2) + z^2`) and whose model box is lower than 1.5 (max.z) gives the cover points behind
/// its box (`FindCoverPointsBehindBox` into a stack point list) while there is room (24). Every object (from the last
/// slot down) standing upright (up.z above 0.95) that can be used to take cover behind and lies within the radius of
/// `pos` (2D) gives the point one unit beyond it, away from `pos` (the normalised 3D direction added).
#[hook(addr = 0x69B860, conv = cdecl, name = "CFormation::FindCoverPoints", expect = "81 EC 58 01 00 00",
       route = "L2", hazards = "x87-transcendental,heap-writes",
       note = "FSQRT only")]
pub fn formation_find_cover_points(px: u32, py: u32, pz: u32, radius: f32) {
    g::<u32>(FORMATION_DESTS).write(0);
    for k in 0..6 {
        g::<u32>(0xC1A43C + k * 4).write(0);
    }
    let pool = g::<GPtr<u8>>(0xB74494).read();
    let mut i = rd::<u32>(pool, 8);
    while i != 0 {
        i -= 1;
        if rd::<i8>(rd::<GPtr<u8>>(pool, 4), i as isize) < 0 {
            continue;
        }
        let a = rd::<u32>(pool, 0).wrapping_add(i.wrapping_mul(0xA18));
        if a == 0 {
            continue;
        }
        cover_points_of_vehicle(GPtr::from_addr(a as usize), px, py, pz, radius);
    }
    let pool = g::<GPtr<u8>>(0xB7449C).read();
    let mut i = rd::<u32>(pool, 8);
    while i != 0 {
        i -= 1;
        if rd::<i8>(rd::<GPtr<u8>>(pool, 4), i as isize) < 0 {
            continue;
        }
        let a = rd::<u32>(pool, 0).wrapping_add(i.wrapping_mul(0x19C));
        if a == 0 {
            continue;
        }
        cover_point_of_object(GPtr::from_addr(a as usize), f32::from_bits(px), f32::from_bits(py), f32::from_bits(pz), radius);
    }
}

/// One vehicle of [`formation_find_cover_points`] (0x69B8BA..0x69B9C8).
fn cover_points_of_vehicle(v: GPtr<u8>, px: u32, py: u32, pz: u32, radius: f32) {
    if rd::<u32>(v, 0x590) != 0 {
        return;
    }
    let (sx, sy, sz) = (x(rd::<f32>(v, 0x44)), x(rd::<f32>(v, 0x48)), x(rd::<f32>(v, 0x4C)));
    let speed = sx.fmul(sx).fadd(sy.fmul(sy)).fadd(sz.fmul(sz)).fsqrt();
    if speed.fcom(x(fbits(0x3BA3D70A))).test_parity(5) {
        return;
    }
    let col = rd::<GPtr<u8>>(model_info_of(v), 0x14);
    if x(rd::<f32>(col, 0x14)).fcom(x(1.5)).test_parity(5) {
        return;
    }
    let mut local = [0u32; 0x4F];
    let lp: GPtr<u8> = GPtr::from_raw(local.as_mut_ptr()).cast();
    find_cover_points_behind_box_b(lp, px, py, pz, rd::<GPtr<u8>>(v, 0x14), col.byte_add(0x18), col, col.byte_add(0xC), radius);
    let n = rd::<i32>(lp, 0);
    for k in 0..n.max(0) {
        let c = g::<i32>(FORMATION_DESTS).read();
        if c < 0x18 {
            let dst = g::<u8>(FORMATION_DESTS + 4 + c as usize * 12);
            for o in [0, 4, 8] {
                wr::<u32>(dst, o, rd::<u32>(lp, 4 + k as isize * 12 + o));
            }
            g::<i32>(FORMATION_DESTS).write(g::<i32>(FORMATION_DESTS).read() + 1);
        }
    }
}

/// `CModelInfo::ms_modelInfoPtrs[entity +0x22]`.
fn model_info_of(e: GPtr<u8>) -> GPtr<u8> {
    g::<GPtr<u8>>(0xA9B0C8 + (rd::<i16>(e, 0x22) as isize * 4) as usize).read()
}

/// One object of [`formation_find_cover_points`] (0x69BA06..0x69BB0E).
fn cover_point_of_object(o: GPtr<u8>, px: f32, py: f32, pz: f32, radius: f32) {
    if le_or_nan_up(o) || object_can_be_used_to_take_cover_behind(o) == 0 {
        return;
    }
    let p = entity_pos(o);
    let mut q = [rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8)];
    let dx = x(q[0]).fsub_m(px);
    let dy = x(q[1]).fsub_m(py);
    let dys = dy.to_f32();
    let d = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt();
    if d.fcom(x(radius)).test_parity(5) {
        return;
    }
    let mut dir = [dx.to_f32(), dys, x(q[2]).fsub_m(pz).to_f32()];
    vector_normalise(GPtr::from_raw(&mut dir));
    for k in 0..3 {
        q[k] = x(dir[k]).fadd_m(q[k]).to_f32();
    }
    let c = g::<i32>(FORMATION_DESTS).read();
    if c >= 0x18 {
        return;
    }
    let dst = g::<u8>(FORMATION_DESTS + 4 + c as usize * 12);
    for (k, v) in q.iter().enumerate() {
        wr::<f32>(dst, k as isize * 4, *v);
    }
    g::<i32>(FORMATION_DESTS).write(g::<i32>(FORMATION_DESTS).read() + 1);
}

/// `up.z <= 0.95` or unordered (`test ah, 41h; jne`): the object is not upright.
fn le_or_nan_up(o: GPtr<u8>) -> bool {
    x(rd::<f32>(rd::<GPtr<u8>>(o, 0x14), 0x28)).fcom(x(fbits(0x3F733333))).test_any(0x41)
}

orig! {
    /// event virtual +0x4 (`GetEventType`)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// event virtual +0x8 (`GetEventPriority`)
    fn v_event_priority(e: GPtr<u8>) -> i32 = thiscall vslot 0x8 => unported;
}

#[hook]
impl TaskSimpleJetPack {
    /// `CTaskSimpleJetPack::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x67E6E0, `ret 0xC`, AL). With an event:
    /// a damage event (type 9) while the ped's health (+0x540) is above 0 refuses, and so does one at or below 0 unless
    /// the ped is in a vehicle (+0x46C bit 0) or has +0x40 bit 8; a player's event type 0x3A is accepted at once (no
    /// clean-up); an event priority below 0x3F refuses. Otherwise (and without an event) the jet pack is taken off: a
    /// player's weapon given back when +0xC is set (+0xC = 0), +8 = 1, both effect systems (+0x64 / +0x68) killed and
    /// cleared, the jet-pack sound turned off; true.
    #[hook(addr = 0x67E6E0, conv = thiscall, name = "CTaskSimpleJetPack::MakeAbortable", expect = "55 8B 6C 24 08 56 57",
           route = "L2", hazards = "heap-writes,ax-al-return")]
    pub fn make_abortable(self, ped: Ped, _priority: i32, event: GPtr<u8>) -> u8 {
        if !event.is_null() {
            if v_event_type(event) == 9
                && (!x(ped.health().read()).fcom(x(0.0)).test_any(0x41)
                    || (rd::<u8>(ped.ptr(), 0x46C) & 1 == 0 && ped.physical_flags().read().bits() & 0x100 == 0))
            {
                return 0;
            }
            if ped_is_player(ped.ptr()) != 0 && v_event_type(event) == 0x3A {
                return 1;
            }
            if v_event_priority(event) < 0x3F {
                return 0;
            }
        }
        if self.switched_weapons().read() && ped_is_player(ped.ptr()) != 0 {
            ped_replace_weapon_when_exiting_vehicle(ped.ptr());
            self.switched_weapons().write(false);
        }
        self.is_finished().write(true);
        for o in [0x64, 0x68] {
            let f = rd::<GPtr<u8>>(self.ptr(), o);
            if !f.is_null() {
                fx_kill(f);
                wr::<u32>(self.ptr(), o, 0);
            }
        }
        ped_audio_turn_off_jet_pack(ped.ped_audio().ptr());
        1
    }
}

#[hook]
impl TaskComplexTrackEntity {
    /// `CTaskComplexTrackEntity::CreateNextSubTask(CPed*)` (0x65F590, `ret 4`): none without the entity (+0xC). After a
    /// `TASK_SIMPLE_GO_TO_POINT_FINE`-type sub task (0xCB): within the radius (`+0x50 < r * r`, ordered) a
    /// `CTaskSimpleGoToPointFine(+0x3C move state, +0x44, 0.25, 0)`, else a `CTaskComplexFollowNodeRoute(6, the entity's
    /// position, 0.5, 0.2, [0x86FCA8], 0, -1, true)`; after anything else (or none) a stand still of 50 ms. A failed `new`
    /// gives null.
    #[hook(addr = 0x65F590, conv = thiscall, name = "CTaskComplexTrackEntity::CreateNextSubTask", expect = "6A FF 68 C1 44 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        if !self.to_track().is_some() {
            return GPtr::NULL;
        }
        let sub = self.sub_task().get().ptr();
        if sub.is_null() || v_task_type(sub) != 0xCB {
            let t = task_new(0x20);
            return if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 0x32, 0, 0, 8.0) };
        }
        let r = x(self.range_min().read());
        if !x(self.dist_to_target_sq().read()).fcom(r.fmul(r)).test_parity(5) {
            let t = task_new(0x24);
            if t.is_null() {
                return GPtr::NULL;
            }
            let (px, py, pz) = (self.go_to_pos().x().bits().read(), self.go_to_pos().y().bits().read(), self.go_to_pos().z().bits().read());
            return go_to_point_fine_ctor_b(t, self.move_ratio().bits().read(), px, py, pz, 0x3E80_0000, 0);
        }
        let t = task_new(0x60);
        if t.is_null() {
            return GPtr::NULL;
        }
        let pos = entity_pos(self.to_track().get().ptr());
        follow_node_route_ctor(t, 6, pos, 0x3F00_0000, 0x3E4C_CCCD, ROUTE_HEIGHT_CHANGE.get(), 0, u32::MAX, 1)
    }
}

orig! {
    /// event virtual +0x28 (`GetSourceEntity`)
    fn v_event_source(e: GPtr<u8>) -> u32 = thiscall vslot 0x28 => unported;
}

/// Whether the target ped knows the owner as a hater or a disliked one: acquaintance sets 4 and 3 (+0x4E0) against
/// the owner's ped type flag.
fn stealth_hates_owner(target: GPtr<u8>, owner: GPtr<u8>) -> bool {
    let acq = target.addr() as u32 + 0x4E0;
    if acquaintance_get(acq, 4) & get_ped_flag(rd::<i32>(owner, 0x598)) != 0 {
        return true;
    }
    acquaintance_get(acq, 3) & get_ped_flag(rd::<i32>(owner, 0x598)) != 0
}

/// `CPedIntelligence::TestForStealthKill(CPed* target, bool quick)` (0x601E00, `ret 8`, AL): false for a target in a
/// vehicle, with +0x46C bit 26, below 1.0 health (ordered) or whose head (bone 5) is below its position; true with
/// `quick`. Else false when the target's state (+0x534) is 6 or more, it is farther than 2.5 from the owner (squared,
/// ordered), the owner is not behind it (`dot(target - owner, forward) <= 0`, ordered), its active task is a
/// kill-on-foot (0x3E8) of the owner, or it hates / dislikes the owner while its current event comes from the owner or
/// its group's (+0x34) event does; else true.
#[hook(addr = 0x601E00, conv = thiscall, name = "CPedIntelligence::TestForStealthKill", expect = "83 EC 18 53 56",
       this = "CPedIntelligence", route = "L2", hazards = "ax-al-return")]
pub fn test_for_stealth_kill(this: GPtr<u8>, target: GPtr<u8>, quick: u32) -> u8 {
    let ped_intelligence = PedIntelligence::from(this);
    let ped = Ped::from(target);
    if ped.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
        return 0;
    }
    let mut bone = [0f32; 3];
    ped_get_bone_position(target, GPtr::from_raw(bone.as_mut_ptr()).cast(), 5, 0);
    if ped.ped_flags().read().contains(PedFlags::IS_DUCKING) {
        return 0;
    }
    if !x(ped.health().read()).fcom(x(1.0)).test_parity(5) {
        return 0;
    }
    let tm = ped.matrix().get();
    if !x(bone[2]).fcom(x(rd::<f32>(entity_pos(target), 8))).test_parity(5) {
        return 0;
    }
    if quick as u8 != 0 {
        return 1;
    }
    if ped.move_state().read() >= 6 {
        return 0;
    }
    let owner = GPtr::<u8>::from(ped_intelligence.ped().read());
    let mut d = [0f32; 3];
    vector_sub(GPtr::from_raw(d.as_mut_ptr()).cast(), entity_pos(target), entity_pos(owner));
    let msq = vector_magnitude_sqr(GPtr::from_raw(d.as_mut_ptr()).cast());
    let c = x(fbits(0x4020_0000));
    if !c.fmul(c).fcom(msq).test_parity(5) {
        return 0;
    }
    let dot = x(d[1]).fmul_m(tm.forward().y().read()).fadd(x(d[2]).fmul_m(tm.forward().z().read())).fadd(x(d[0]).fmul_m(tm.forward().x().read()));
    if !dot.fcom(x(0.0)).test_parity(0x41) {
        return 0;
    }
    let active = tm_get_active_task(ped.intelligence().read().byte_add(4));
    if !active.is_null() && v_task_type(active) == 0x3E8 && rd::<GPtr<u8>>(active, 0x10) == owner {
        return 0;
    }
    let hist = || ped.intelligence().read().byte_add(0x38);
    if !history_get_current_event(hist()).is_null()
        && v_event_source(history_get_current_event(hist())) == owner.addr() as u32
        && stealth_hates_owner(target, owner)
    {
        return 0;
    }
    let grp = ped_groups_get_peds_group(target.addr() as u32);
    if grp == 0 {
        return 1;
    }
    let ev = rd::<GPtr<u8>>(GPtr::from_addr(grp as usize), 0x34);
    if ev.is_null() || v_event_source(ev) != owner.addr() as u32 {
        return 1;
    }
    u8::from(!stealth_hates_owner(target, owner))
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TEST_FOR_STEALTH_KILL,
    HOOK_TASK_SIMPLE_JET_PACK_MAKE_ABORTABLE,
    HOOK_TASK_COMPLEX_TRACK_ENTITY_CREATE_NEXT_SUB_TASK,
    HOOK_FORMATION_DISTRIBUTE_DESTINATIONS_COVER_POINTS,
    HOOK_FORMATION_DISTRIBUTE_DESTINATIONS_PEDS_TO_ATTACK,
    HOOK_FORMATION_FIND_COVER_POINTS,
    HOOK_VECTOR3_PUSH_BACK,
    HOOK_SHELTER_GET_DISPLACEMENT,
    HOOK_PED_LIST_EMPTY,
    HOOK_PED_LIST_BUILD_LIST_OF_PEDS_OF_PED_TYPE,
    HOOK_TASK_ALLOCATOR_KILL_ON_FOOT_ALLOCATE_TASKS,
    HOOK_TASK_ALLOCATOR_PLAYER_COMMAND_ATTACK_ALLOCATE_TASKS,
    HOOK_TASK_ALLOCATOR_KILL_THREATS_DRIVEBY_ALLOCATE_TASKS,
];
