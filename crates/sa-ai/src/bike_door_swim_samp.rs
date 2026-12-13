//! `CTaskSimplePickUpBike::StartAnim` / `ProcessPed`, `CTaskComplexGotoDoorAndOpen::ControlSubTask` and the
//! `CTaskSimpleSwim` destructor, executed by the original under SA:MP 0.3.7 (`catalog/samp-priority.csv`)
//! (PORT-AI-7). Ported from the 1.0 US bytes (the exe wins over gta-reversed). Every call to another catalogued
//! function goes through `orig!` at the original address.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::rdata;
use sa_core::timer::TIME_MS;
use crate::views::Task;
use sa_anim::views::AnimBlendAssociation;

/// `CVehicleAnimGroupData::m_vehicleAnimGroups` (0x94 bytes each)
const VEH_ANIM_GROUPS: u32 = 0xC1CDC0;
/// `CTaskSimplePickUpBike::FinishAnimPickUpBikeCB`
const PICK_UP_BIKE_CB: u32 = 0x6462F0;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_set_finish_callback;
use sa_core::bindings::clump_get_association;
use crate::bindings::go_to_point_ctor;
use crate::bindings::ik_chain_update_target;
use sa_anim::bindings::vehicle_anim_group_get_group as veh_anim_group_get_group;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::fx_play as fx_system_play;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_stream::bindings::anim_remove_block_ref as anim_remove_anim_block_ref;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::fx_copy_parent_matrix as fx_system_copy_parent_matrix;
use sa_world::bindings::fx_kill as fx_system_kill;
use sa_world::bindings::intel_find_task_by_type;
use sa_world::bindings::membership_get_leader;
use crate::bindings::ped_groups_get_peds_group as groups_get_peds_group;
use sa_world::bindings::ped_restore_heading_rate;
use sa_world::bindings::run_anim_ctor;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_simple_dtor;
use sa_world::bindings::fx_create_system as fx_manager_create_fx_system;
use sa_world::bindings::is_sunbather as population_is_sunbather;
use sa_world::bindings::swim_ctor;
use sa_world::bindings::die_ctor as complex_die_ctor;
use crate::views::TaskManager;
use crate::views::{TaskComplexGotoDoorAndOpen, TaskSimpleIkLookAt, TaskSimpleIkPointArm, TaskSimpleSwim};
use sa_core::view::View;
use sa_anim::manager::ANIM_ASSOC_GROUPS;
use sa_world::views::Ped;
use crate::views::{TaskComplexInWater, TaskSimpleCarJumpOut, TaskSimplePickUpBike};
orig! {
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskSimplePickUpBike::StartAnim(const CPed*)` (0x64AE90, `ret 4`)
    fn o_pick_up_bike_start_anim(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64AE90 => unported;
    /// `CEvent::GetEventType` (vtable +4)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetEventPriority` (vtable +8)
    fn v_event_priority(e: GPtr<u8>) -> i32 = thiscall vslot 0x8 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `IKChain_c::UpdateEntity(CEntity*)` (0x617E00, `ret 4`)
    fn ik_chain_update_entity(c: GPtr<u8>, e: u32) = thiscall 0x617E00 => unported;
    /// `IKChain_c::UpdateOffset(int32 bone, CVector offset)` (0x617E20, `ret 0x10`; the vector by value)
    fn ik_chain_update_offset(c: GPtr<u8>, bone: u32, x: u32, y: u32, z: u32) = thiscall 0x617E20 => unported;
}

#[hook]
impl TaskSimplePickUpBike {
    /// `CTaskSimplePickUpBike::StartAnim(const CPed*)` (0x64AE90, `ret 4`): by the door (+0x14) and the bike's roll
    /// (its matrix right.z, +0x14 → +8): doors 0xA / 0xB pick 0x15F when right.z is above 0.0 (`test ah, 0x41; je`)
    /// else 0x161; other doors 0x160 when below 0.0 (`test ah, 5; jp`) else 0x162. The anim of the bike's anim group
    /// is blended at 8.0, kept (+0xC) with `FinishAnimPickUpBikeCB`.
    #[hook(addr = 0x64AE90, conv = thiscall, name = "CTaskSimplePickUpBike::StartAnim", expect = "56 8B F1 8B 46 14",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn start_anim(self, ped: Ped) {
        let door = self.target_door().read() as u32;
        let veh = self.veh().get();
        let rz = x(rd::<f32>(GPtr::<u8>::from(veh.matrix().read()), 8)).fcom(x(rdata::ZERO.get()));
        let anim = if door == 0xA || door == 0xB {
            if rz.test_any(0x41) { 0x161 } else { 0x15F }
        } else if rz.test_parity(0x05) {
            0x162
        } else {
            0x160
        };
        let id = u32::from(rd::<u8>(veh.handling_data().read(), 0xDE));
        let ag: GPtr<u8> = GPtr::from_addr(id.wrapping_mul(0x94).wrapping_add(VEH_ANIM_GROUPS) as usize);
        let group = veh_anim_group_get_group(ag, anim as i32) as u32;
        let a = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), group, anim, f32::from_bits(0x4100_0000));
        self.anim().write(a.into());
        assoc_set_finish_callback(a, PICK_UP_BIKE_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }

    /// `CTaskSimplePickUpBike::ProcessPed(CPed*)` (0x64D910, `ret 4`): done (AL = 1) when finished (+8) or without a
    /// bike (+0x10). Starts the anim when none plays; then, unless the bike's flag byte +0x614 already has bit 3, sets
    /// it once a pick-up anim (0x15F..0x162, assoc +0x2C) is past [0x86F0DC] in its current time (+0x20). AL = 0.
    #[hook(addr = 0x64D910, conv = thiscall, name = "CTaskSimplePickUpBike::ProcessPed", expect = "56 8B F1 8A 46 08",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "car-ai")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        if self.has_anim_finished().read() || !self.veh().is_some() {
            return 1;
        }
        if !self.anim().is_some() {
            o_pick_up_bike_start_anim(self.ptr(), ped);
        }
        let veh = self.veh().get().ptr();
        let fl = rd::<u8>(veh, 0x614);
        if fl & 8 != 0 {
            return 0;
        }
        let a = self.anim().get().ptr();
        if a.is_null() {
            return 0;
        }
        let id = AnimBlendAssociation::from(a).anim_id().read() as u16;
        if (0x15F..=0x162).contains(&id) && !x(AnimBlendAssociation::from(a).current_time().read()).fcom(x(g::<f32>(0x86F0DC).read())).test_any(0x41) {
            wr::<u8>(veh, 0x614, fl | 8);
        }
        0
    }
}

#[hook]
impl TaskComplexGotoDoorAndOpen {
    /// `CTaskComplexGotoDoorAndOpen::ControlSubTask(CPed*)` (0x66C1F0, `ret 4`): with a timer (+0x30; +0x31 restarts it
    /// at now into +0x28) that has run out (`now >= start + +0x2C`, unsigned), or without a door entity (+0xC) and with
    /// flag bit 0 of +0x34, the sub-task is asked to abort (`MakeAbortable(ped, 1, null)`); when it agrees, a player's
    /// pad 0 gets bit 3 of +0x10E and the result is null. Otherwise the sub-task (+8).
    #[hook(addr = 0x66C1F0, conv = thiscall, name = "CTaskComplexGotoDoorAndOpen::ControlSubTask", expect = "56 8B F1 8A 46 30",
           route = "L2", hazards = "heap-writes")]
    pub fn control_sub_task(self, ped: GPtr<u8>) -> u32 {
        let mut stop = false;
        if self.byte30().read() != 0 {
            if self.refresh_time().read() {
                self.start_time().write(TIME_MS.get());
                self.refresh_time().write(false);
            }
            let end = self.offset_time().read().wrapping_add(self.start_time().read());
            stop = TIME_MS.get() >= end;
        }
        if !stop {
            stop = !self.object().is_some() && self.flags().read() & 1 != 0;
        }
        if stop && v_make_abortable(self.sub_task().get().ptr(), ped, 1, 0) != 0 {
            if ped_is_player(ped) != 0 {
                let pad = pad_get_pad(0);
                wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) | 8);
            }
            return 0;
        }
        self.sub_task().bits().read()
    }
}

/// `CTaskSimpleSwim::~CTaskSimpleSwim` (0x688A00): `vtbl = 0x870920`; with +9 set releases the anim block of the
/// player's swim block (`(ped [0xB4EA34] +0x58C - 0xB5D4A0) >> 5`, arithmetic); drops the references at +0x38 and
/// +0x20; the `CTaskSimple` destructor.
#[hook(addr = 0x688A00, conv = thiscall, name = "CTaskSimpleSwim::~CTaskSimpleSwim", expect = "6A FF 68 28 6C 84 00",
       route = "L2", hazards = "heap-writes")]
pub fn swim_dtor(this: GPtr<u8>) {
    let task_simple_swim = TaskSimpleSwim::from(this);
    task_simple_swim.vtable().write(0x870920);
    if task_simple_swim.anim_block_ref_added().read_raw() != 0 {
        let p = ANIM_ASSOC_GROUPS.get();
        let idx = (rd::<u32>(p, 0x58C).wrapping_sub(0xB5D4A0) as i32) >> 5;
        anim_remove_anim_block_ref(idx as u32);
    }
    for off in [0x38, 0x20] {
        let slot = this.byte_add(off);
        let e = rd::<GPtr<u8>>(slot, 0);
        if !e.is_null() {
            entity_clean_up_old_reference(e.into(), slot.cast::<u8>());
        }
    }
    task_simple_dtor(this);
}

#[hook]
impl TaskSimpleSwim {
    /// `CTaskSimpleSwim::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x68B100, `ret 0xC`): an urgent abort
    /// (priority 2) blends the ped's anim 3 of its anim group (+0x4D4) at 1000.0, sets +0x534 / +0x538 = 1, blends out
    /// the swim anim (+0xC, unless 0xBF) at -1000.0 and restores the heading rate; urgent aborts and events of priority
    /// >= 0x47 or of type 9 with +0x40 and +0xC set kill the fx system (+0x5C) and return AL = 1. Otherwise AL = 0.
    #[hook(addr = 0x68B100, conv = thiscall, name = "CTaskSimpleSwim::MakeAbortable", expect = "83 7C 24 08 02",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "air-water")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if priority == 2 {
            anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), 3, f32::from_bits(0x447A_0000));
            ped.move_state().write(1);
            ped.swimming_move_state().write(1);
            let anim = rd::<u32>(self.ptr(), 0xC);
            if anim != 0xBF {
                let a = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), anim);
                if !a.is_null() {
                    wr::<f32>(a, 0x1C, -1000.0);
                }
            }
            ped_restore_heading_rate(ped.ptr());
        } else {
            if event.is_null() {
                return 0;
            }
            if v_event_priority(event) < 0x47
                && !(v_event_type(event) == 9 && rd::<u8>(event, 0x40) != 0 && rd::<u8>(event, 0xC) != 0)
            {
                return 0;
            }
        }
        let fx = self.fx_system().read();
        if !fx.is_null() {
            fx_system_kill(fx);
            self.fx_system().write(GPtr::NULL);
        }
        1
    }

    /// `CTaskSimpleSwim::CreateFxSystem(CPed*, RwMatrix*)` (0x68A9F0, `ret 8`; the ped is unused): `g_fxMan`
    /// (0xA9AE80) creates the system named at 0x870954 at a zero offset (a stack vector; Rust local) on the matrix; a
    /// created system (+0x5C) copies its parent matrix and plays.
    #[hook(addr = 0x68A9F0, conv = thiscall, name = "CTaskSimpleSwim::CreateFxSystem", expect = "83 EC 0C 8B 44 24 14",
           route = "L2", hazards = "heap-writes", recs = "air-water")]
    pub fn create_fx_system(self, _ped: GPtr<u8>, matrix: u32) {
        let mut v = [0u32; 3];
        let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
        let fx = fx_manager_create_fx_system(GPtr::from_addr(0xA9AE80), GPtr::from_addr(0x870954), vp, GPtr::from_addr(matrix as usize), 0);
        self.fx_system().write(fx);
        if !fx.is_null() {
            fx_system_copy_parent_matrix(fx);
            fx_system_play(self.fx_system().read());
        }
    }
}

#[hook]
impl TaskSimpleCarJumpOut {
    /// `CTaskSimpleCarJumpOut::CTaskSimpleCarJumpOut(CVehicle*, int32 door, CTaskUtilityLineUpPedWithCar*)` (0x64BE40,
    /// `ret 0xC`): `CTaskSimple` base, door +0x18, `vtbl = 0x86EE70`, byte +8 = 0, +0xC = 0, vehicle +0x10, +0x14 = 0,
    /// bytes +0x1C / +0x1D = 0, line-up +0x20; with a vehicle the reference is registered and +0x14 = its speed
    /// `fsqrt((x·x + y·y) + z·z)` of the move speed (+0x44) as f32.
    #[hook(addr = 0x64BE40, conv = thiscall, name = "CTaskSimpleCarJumpOut::Constructor", expect = "6A FF 68 78 30 84 00",
           route = "L2", hazards = "heap-writes,x87-transcendental", recs = "car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, door: u32, lineup: u32) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        self.door().write(door);
        self.vtable().write(0x86EE70);
        self.finished_anim().write(false);
        self.anim().write(None);
        wr::<GPtr<u8>>(self.ptr(), 0x10, veh);
        self.initial_veh_speed().write(0.0);
        self.door_flags_to_clear().write(0);
        self.num_getting_in_to_clear().write(0);
        self.line_up_task().bits().write(lineup);
        if !veh.is_null() {
            entity_register_reference(veh.into(), self.veh().ptr());
            let v = rd::<GPtr<u8>>(self.ptr(), 0x10);
            let (vx, vy, vz) = (x(rd::<f32>(v, 0x44)), x(rd::<f32>(v, 0x48)), x(rd::<f32>(v, 0x4C)));
            self.initial_veh_speed().write(vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt().to_f32());
        }
        self.ptr()
    }
}

#[hook]
impl TaskComplexGotoDoorAndOpen {
    /// `CTaskComplexGotoDoorAndOpen::CreateNextSubTask(CPed*)` (0x66C0D0, `ret 4`): only after the 0x384 sub-task. The
    /// second time (+0x34 bit 1) a player's pad 0 gets bit 3 of +0x10E and the result is null; the first time a ped
    /// without secondary task 4 gets `CTaskSimpleRunAnim(0, 0x99, 8.0, false)` there (null when the pool is full), then
    /// `CTaskSimpleGoToPoint(4, &+0x1C, 0.2, false, false)` and +0x34 bit 1 is set.
    #[hook(addr = 0x66C0D0, conv = thiscall, name = "CTaskComplexGotoDoorAndOpen::CreateNextSubTask", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        if v_task_type(self.sub_task().get().ptr()) != 0x384 {
            return GPtr::NULL;
        }
        if self.flags().read() & 2 != 0 {
            if ped_is_player(ped.ptr()) != 0 {
                let pad = pad_get_pad(0);
                wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) | 8);
            }
            return GPtr::NULL;
        }
        if TaskManager::from(ped.intelligence().read().byte_add(4)).get_task_secondary(4).is_none() {
            let t = task_new(0x20);
            let r = if t.is_null() { t } else { run_anim_ctor(t, 0, 0x99, f32::from_bits(0x4100_0000), 0) };
            TaskManager::from(ped.intelligence().read().byte_add(4)).set_task_secondary(r.into(), 4);
        }
        let t = task_new(0x30);
        let r = if t.is_null() { t } else { go_to_point_ctor(t, 4, self.end().ptr(), 0x3E4C_CCCD, 0, 0) };
        self.flags().write(self.flags().read() | 2);
        r
    }
}

#[hook]
impl TaskSimpleIkLookAt {
    /// `CTaskSimpleIKLookAt::UpdateLookAtInfo(const char*, CPed*, CEntity* target, int32 time, int32 bone, CVector
    /// offset, bool, float speed, int32 blendTime, int32)` (0x634050, `ret 0x30`; the name, ped and last argument are
    /// unused): replaces the target reference (+0x28; +0x40 = target set), stores bone (+0x2C), offset (+0x30), flag
    /// byte (+0x58), time (+8), speed (+0x3C), blend time (+0xC), the end times +0x48 = now + time and +0x50 = now +
    /// blend time, +0x4C = 1.0, +0x54 = 0; an active IK chain (+0x10) is updated (entity, offset, target).
    #[hook(addr = 0x634050, conv = thiscall, name = "CTaskSimpleIKLookAt::UpdateLookAtInfo", expect = "55 56 8B F1 8B 4E 28",
           route = "L2", hazards = "heap-writes")]
    #[allow(clippy::too_many_arguments)]
    pub fn update_look_at_info(self, _name: u32, _ped: u32, target: GPtr<u8>, time: u32, bone: u32,
                                          ox: u32, oy: u32, oz: u32, b: u32, speed: u32, blend: u32, _a12: u32) {
        let slot = self.target_entity().ptr();
        let old = rd::<GPtr<u8>>(slot, 0);
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
        }
        wr::<GPtr<u8>>(slot, 0, target);
        if !target.is_null() {
            entity_register_reference(target.into(), slot);
            self.target_entity_existed().write(true);
        } else {
            self.target_entity_existed().write(false);
        }
        wr::<u32>(self.ptr(), 0x2C, bone);
        self.offset_pos().x().bits().write(ox);
        self.offset_pos().y().bits().write(oy);
        self.offset_pos().z().bits().write(oz);
        self.use_torso().write_raw(b as u8);
        self.duration().write(time as i32);
        self.speed().bits().write(speed);
        self.blend_duration().write(blend as i32);
        let now = TIME_MS.get();
        self.end_time().write((time.wrapping_add(now)) as i32);
        self.target_blend().write(1.0);
        self.target_time().write((now.wrapping_add(blend)) as i32);
        self.is_blending_out().write(0);
        let chain: GPtr<u8> = self.ik_chain().read().into();
        if !chain.is_null() {
            ik_chain_update_entity(chain, rd::<u32>(slot, 0));
            let (x0, y0, z0) = (self.offset_pos().x().bits().read(), self.offset_pos().y().bits().read(), self.offset_pos().z().bits().read());
            ik_chain_update_offset(self.ik_chain().read().into(), rd::<u32>(self.ptr(), 0x2C), x0, y0, z0);
            ik_chain_update_target(self.ik_chain().read().into(), 1);
        }
    }
}

#[hook]
impl TaskSimpleIkPointArm {
    /// `CTaskSimpleIKPointArm::UpdatePointArmInfo(const char*, CEntity* target, int32 bone, CVector offset, float speed,
    /// int32 blendTime)` (0x634370, `ret 0x20`; FRONTIER-2 batch `frontier2-5`, user-hit in free roam; the name is unused):
    /// replaces the target reference (+0x28; +0x40 = target set), stores bone (+0x2C), offset (+0x30), speed (+0x3C) and
    /// blend time (+0xC), the end times +0x48 = now + 999999 and +0x50 = now + blend time, +0x4C = 1.0, +0x54 = 0; an
    /// active IK chain (+0x10) is updated (entity, offset, target).
    #[hook(addr = 0x634370, conv = thiscall, name = "CTaskSimpleIKPointArm::UpdatePointArmInfo", expect = "55 56 8B F1 8B 4E 28",
           route = "L2", hazards = "heap-writes")]
    #[allow(clippy::too_many_arguments)]
    pub fn update_point_arm_info(self, _name: u32, target: GPtr<u8>, bone: u32, ox: u32, oy: u32,
                                              oz: u32, speed: u32, blend: u32) {
        let slot = self.target_entity().ptr();
        let old = rd::<GPtr<u8>>(slot, 0);
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
        }
        wr::<GPtr<u8>>(slot, 0, target);
        if !target.is_null() {
            entity_register_reference(target.into(), slot);
            self.target_entity_existed().write(true);
        } else {
            self.target_entity_existed().write(false);
        }
        wr::<u32>(self.ptr(), 0x2C, bone);
        self.offset_pos().x().bits().write(ox);
        self.offset_pos().y().bits().write(oy);
        self.offset_pos().z().bits().write(oz);
        self.speed().bits().write(speed);
        self.blend_duration().write(blend as i32);
        let now = TIME_MS.get();
        self.end_time().write((now.wrapping_add(0xF423F)) as i32);
        self.target_blend().write(1.0);
        self.target_time().write((now.wrapping_add(blend)) as i32);
        self.is_blending_out().write(0);
        let chain: GPtr<u8> = self.ik_chain().read().into();
        if !chain.is_null() {
            ik_chain_update_entity(chain, rd::<u32>(slot, 0));
            let (x0, y0, z0) = (self.offset_pos().x().bits().read(), self.offset_pos().y().bits().read(), self.offset_pos().z().bits().read());
            ik_chain_update_offset(self.ik_chain().read().into(), rd::<u32>(self.ptr(), 0x2C), x0, y0, z0);
            ik_chain_update_target(self.ik_chain().read().into(), 1);
        }
    }
}

#[hook]
impl TaskComplexInWater {
    /// `CTaskComplexInWater::CreateFirstSubTask(CPed*)` (0x635200, `ret 4`): players and sunbather models swim
    /// (`CTaskSimpleSwim(null, null)`); a ped with +0x470 bit 0x100000 drowns (`CTaskComplexDie(0x35, 0, 0x8C, 4.0,
    /// 0, ...)`); a member of a group led by a player (leader +0x480 set) swims after the leader; a mission ped
    /// (+0x484 == 2) with a 0x384 task swims to that task's target (+0xC, copied to a stack vector first; Rust local);
    /// everyone else runs anim 0xE (`CTaskSimpleRunAnim(0, 0xE, 8.0, false)`). Null when the pool is full.
    #[hook(addr = 0x635200, conv = thiscall, name = "CTaskComplexInWater::CreateFirstSubTask", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes", recs = "air-water")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped_is_player(ped.ptr()) != 0 || population_is_sunbather(i32::from(ped.model_index().read() as i16)) != 0 {
            let t = task_new(0x64);
            return if t.is_null() { t } else { swim_ctor(t, GPtr::NULL, 0) };
        }
        if ped.ped_flags2().read().bits() & 0x10_0000 != 0 {
            let t = task_new(0x28);
            return if t.is_null() { t } else { complex_die_ctor(t, 0x35, 0, 0x8C, f32::from_bits(0x4080_0000), f32::from_bits(0), 0, 0, 0, 0) };
        }
        let grp = GPtr::from_addr(groups_get_peds_group(ped.ptr().addr() as u32) as usize);
        if !grp.is_null() {
            let ms = grp.byte_add(8);
            if !membership_get_leader(ms).is_null() && rd::<u32>(membership_get_leader(ms), 0x480) != 0 {
                let t = task_new(0x64);
                if t.is_null() {
                    return t;
                }
                let leader = membership_get_leader(ms);
                return swim_ctor(t, GPtr::NULL, leader.addr() as u32);
            }
        }
        if ped.created_by().read() == 2 && !intel_find_task_by_type(ped.intelligence().read(), 0x384).is_null() {
            let src = intel_find_task_by_type(ped.intelligence().read(), 0x384).byte_add(0xC);
            let mut v = [Task::from(src).vtable().read(), Task::from(src).parent().bits().read(), rd::<u32>(src, 8)];
            let t = task_new(0x64);
            if t.is_null() {
                return t;
            }
            let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
            return swim_ctor(t, GPtr::from_addr((vp.addr() as u32) as usize), 0);
        }
        let t = task_new(0x20);
        if t.is_null() { t } else { run_anim_ctor(t, 0, 0xE, f32::from_bits(0x4100_0000), 0) }
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_PICK_UP_BIKE_START_ANIM,
    HOOK_TASK_SIMPLE_PICK_UP_BIKE_PROCESS_PED,
    HOOK_TASK_COMPLEX_GOTO_DOOR_AND_OPEN_CONTROL_SUB_TASK,
    HOOK_SWIM_DTOR,
    HOOK_TASK_SIMPLE_SWIM_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_SWIM_CREATE_FX_SYSTEM,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_GOTO_DOOR_AND_OPEN_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_SIMPLE_IK_LOOK_AT_UPDATE_LOOK_AT_INFO,
    HOOK_TASK_SIMPLE_IK_POINT_ARM_UPDATE_POINT_ARM_INFO,
    HOOK_TASK_COMPLEX_IN_WATER_CREATE_FIRST_SUB_TASK,
];
