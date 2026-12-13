//! The car tasks a jacked ped (or its passenger) reacts with (batch `carjack-1`): `CTaskComplexDestroyCar::ControlSubTask`
//! and `CTaskComplexDestroyCarArmed`'s constructor (attack the car CJ drove off in),
//! `CTaskComplexDragPedFromCar::CreateFirstSubTask` (pull CJ back out) and
//! `CTaskComplexScreamInCarThenLeave::CreateSubTask` (a passenger screams, then gets out and runs). Ported from the
//! 1.0 US bytes (gta-reversed as a reading aid; the bytes win). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;

use sa_world::bindings::leave_car_and_flee_ctor;
use sa_pop::bindings::vehicle_is_driver;
use crate::bindings::vehicle_is_passenger;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::compute_target_door_to_exit;
use sa_world::bindings::is_player_on_a_mission;
use sa_world::bindings::ped_get_weapon_skill;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::wander_get_wander_task_by_ped_type;
use sa_world::bindings::weapon_is_type_melee;
use crate::bindings::create_sub_task_o_63e040 as enter_car_create_sub_task;
use sa_world::bindings::ped_set_current_weapon_slot;
use sa_world::bindings::simple_car_drive_ctor as car_drive_ctor;
use crate::views::TaskManager;
use crate::views::{PedIntelligence, TaskComplexDestroyCar, TaskComplexDestroyCarArmed, TaskComplexDragPedFromCar, TaskComplexEnterCarFlags};
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata;
use crate::views::TaskComplexScreamInCarThenLeave;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CTaskComplexEnterCar::CreateFirstSubTask(CPed*)` (0x643A60, `ret 4`)
    fn enter_car_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall 0x643A60 => unported;
    impl TaskComplexDestroyCar {
        /// `CTaskComplexDestroyCar::CreateSubTask(int32, CPed*)` (0x6287A0, `ret 8`)
        pub fn create_sub_task(self, ty: u32, ped: Ped) -> GPtr<u8> = thiscall 0x6287A0 => unported;
    }
}

/// 0.0
const ZERO: usize = 0x858B50;

#[hook]
impl TaskComplexDestroyCar {
    /// `CTaskComplexDestroyCar::ControlSubTask(CPed*)` (0x6288C0, `ret 4`). No vehicle (+0x10) or its health (+0x4C0) ≤ 0
    /// (`fcomp`, NaN continues): NULL. Byte +0xC set: the task's `CreateFirstSubTask`. Melee sub-task (0x3EC) with a
    /// non-melee current weapon → 0x3ED; armed (0x3ED) with an empty current slot (ammo +0x5AC) for a non-player: the
    /// first slot with ammo becomes current, none → slot 0 and 0x3EC. A switch replaces an urgently aborted sub-task
    /// through `CreateSubTask(type, ped)`; otherwise the sub-task stays.
    #[hook(addr = 0x6288C0, conv = thiscall, name = "CTaskComplexDestroyCar::ControlSubTask", expect = "53 8B D9 8B 43 10",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let v = self.vehicle_to_destroy().get();
        if v.is_null() || matches!(x(v.health().read()).fcom(x(g::<f32>(ZERO).read())), Cmp::Less | Cmp::Equal) {
            return GPtr::NULL;
        }
        if self.needs_to_create_first_sub_task().read_raw() != 0 {
            return v_create_first_sub_task(self.into(), ped);
        }
        let slot = isize::from(ped.active_weapon_slot().read());
        let next = match v_get_task_type(self.sub_task().read().into()) {
            0x3EC => {
                if weapon_is_type_melee(ped.ptr().byte_add(0x5A0 + slot * 0x1C)) != 0 {
                    return self.sub_task().read().into();
                }
                0x3ED
            }
            0x3ED => {
                if rd::<u32>(ped.ptr(), 0x5AC + slot * 0x1C) != 0 || ped_is_player(ped.into()) != 0 {
                    return self.sub_task().read().into();
                }
                let mut i = 0u32;
                while i < 13 {
                    if rd::<i32>(ped.ptr(), 0x5AC + i as isize * 0x1C) > 0 {
                        ped_set_current_weapon_slot(ped.into(), i as i32);
                        return self.sub_task().read().into();
                    }
                    i += 1;
                }
                ped_set_current_weapon_slot(ped.into(), 0);
                0x3EC
            }
            _ => return self.sub_task().read().into(),
        };
        if v_make_abortable(self.sub_task().read().into(), ped, 1, GPtr::NULL) != 0 {
            return self.create_sub_task(next, ped);
        }
        self.sub_task().read().into()
    }
}

#[hook]
impl TaskComplexDragPedFromCar {
    /// `CTaskComplexDragPedFromCar::CreateFirstSubTask(CPed*)` (0x643D00, `ret 4`). The ped to drag (+0x50) must sit in its
    /// vehicle (+0x58C, +0x46C bit 8) as a passenger or the driver, else `CTaskComplexEnterCar::CreateSubTask(0xC8)`. The
    /// car (+0xC) becomes that vehicle (old reference cleaned, new one registered); flag byte +0x10: bit 0 = the dragged
    /// ped drives it, bit 1 cleared, bit 2 set. The target door (+0x1C) is `ComputeTargetDoorToExit(car, ped)` unless the
    /// handling flags (+0x384 → +0xCC) have bit 0x200 or the dragged ped's vehicle is class 9 / type 2 (then 0); then
    /// `CTaskComplexEnterCar::CreateFirstSubTask(ped)`.
    #[hook(addr = 0x643D00, conv = thiscall, name = "CTaskComplexDragPedFromCar::CreateFirstSubTask", expect = "56 8B F1 8B 46 50",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let p = self.ped().get();
        let ok = !p.is_null()
            && rd::<u32>(p.ptr(), 0x58C) != 0
            && p.ped_flags().read().bits() & 0x100 != 0
            && (vehicle_is_passenger(p.vehicle().read().into(), p.into()) != 0 || {
                let p = self.ped().get();
                vehicle_is_driver(p.vehicle().read().into(), p.into()) != 0
            });
        if !ok {
            return enter_car_create_sub_task(self.into(), 0xC8, ped.into());
        }
        let slot = self.ptr().byte_add(0xC);
        let old = self.car().get();
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
        }
        let v = self.ped().get().vehicle().get();
        self.car().write(v.into());
        entity_register_reference(v.into(), slot);
        let car = self.car().get();
        let p = self.ped().get();
        let mut fl = self.flags_10().read().bits();
        fl = if car.driver().get() == p { fl | 1 } else { fl & 0xFE };
        self.flags_10().write(TaskComplexEnterCarFlags::from_bits_retain(fl));
        self.flags_10().write(TaskComplexEnterCarFlags::from_bits_retain((fl & 0xFD) | 4));
        if car.is_null() {
            return enter_car_create_first_sub_task(self.into(), ped);
        }
        let pv = p.vehicle().get();
        if rd::<u32>(car.handling_data().read(), 0xCC) & 0x200 != 0 || rd::<u32>(pv.ptr(), 0x590) == 9 || rd::<u32>(pv.ptr(), 0x594) == 2 {
            self.target_seat().write(0);
        } else {
            let door = compute_target_door_to_exit(car.into(), p.into()) as u32;
            self.target_seat().write(door as i32);
        }
        enter_car_create_first_sub_task(self.into(), ped)
    }
}

/// The stand-in for the original's argument slot (see [`TaskComplexDestroyCarArmed::constructor_port`]).
static STALE_REF_CELL: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

#[hook]
impl TaskComplexDestroyCarArmed {
    /// `CTaskComplexDestroyCarArmed::CTaskComplexDestroyCarArmed(CVehicle*, a, b, c)` (0x621F50, `ret 0x10`, SEH frame):
    /// `CTaskComplex()`, vtable 0x86D9C4, +0x10 the vehicle, +0x14..+0x4C zero, +0x50 (byte) 0, +0x54 -1, +0x58 / +0x5C
    /// / +0x60 the three arguments. With a vehicle the original registers a reference to its own *argument slot*
    /// (`lea eax, [esp+0x18]`), not to +0x10; here the reference is a private static cell holding the vehicle, so
    /// the stale write the world later makes through it lands there instead of in a dead stack slot (+0x10 itself is never
    /// cleared, as in the original). Nothing reads the cell, so one shared static serves every call.
    #[hook(addr = 0x621F50, conv = thiscall, name = "CTaskComplexDestroyCarArmed::Constructor", expect = "6A FF 68 C8 F7 83 00",
           route = "L2", hazards = "heap-writes", recs = "carjack",
           note = "the original registers the vehicle reference at its argument slot; the port at a static cell")]
    pub fn constructor(self, veh: GPtr<u8>, a: u32, b: u32, c: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.vtable().write(0x86D9C4);
        self.veh_to_destroy().write(veh.into());
        for off in (0x14..=0x34).step_by(4) {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.ctor58().write(a);
        self.ctor5_c().write(b);
        for off in (0x38..=0x4C).step_by(4) {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.goto_point_and_stand_still().write_raw(0);
        self.dword54().write(-1);
        self.ctor60().write(c);
        if !veh.is_null() {
            STALE_REF_CELL.store(veh.addr() as u32, core::sync::atomic::Ordering::Relaxed);
            entity_register_reference(veh.into(), GPtr::from_raw(STALE_REF_CELL.as_ptr()).cast());
        }
        self.into()
    }
}

/// `CTaskComplexScreamInCarThenLeave::CreateSubTask(int32 type, CPed*)` (0x642510, `ret 8`; entry `nop; jmp` into the
/// protection's relocated `mov eax, fs:[0]`). Vehicle +0xC. 0x2C2 → `CTaskComplexLeaveCarAndFlee(veh, veh position, 0,
/// 0, wait)` with wait = 0 on a mission (`IsPlayerOnAMission`), else `rand() & 0x3FF > 0x200` (call site 0x642623,
/// drawn before the allocation) ? 0 : 1; 0x2C5 → the timer (+0x14) starts for 5000 ms and `CTaskSimpleCarDrive(veh,
/// 0, 0)`; 0x516 → the ped's primary default task becomes `GetWanderTaskByPedType(ped)` (the intelligence read first),
/// NULL; others NULL.
#[hook(addr = 0x642510, conv = thiscall, name = "CTaskComplexScreamInCarThenLeave::CreateSubTask", expect = "90 E9 76 FD DB FF",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn scream_in_car_then_leave_create_sub_task(this: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> {
    let task_complex_scream_in_car_then_leave = TaskComplexScreamInCarThenLeave::from(this);
    let flee = |this: GPtr<u8>, wait: u32| {
        let t = task_new(0x28);
        if t.is_null() {
            return t;
        }
        let v = rd::<GPtr<u8>>(this, 0xC);
        let m = rd::<GPtr<u8>>(v, 0x14);
        let pos = if m.is_null() { v.byte_add(4) } else { m.byte_add(0x30) };
        leave_car_and_flee_ctor(t, v, pos, 0, 0, wait)
    };
    match ty {
        0x2C2 => {
            if is_player_on_a_mission() != 0 {
                return flee(this, 0);
            }
            let r = sa_core::orig::at_site(0x642623, rand) & 0x3FF;
            flee(this, u32::from(r <= 0x200))
        }
        0x2C5 => {
            task_complex_scream_in_car_then_leave.timer().start_time().write(g::<u32>(0xB7CB84).read());
            task_complex_scream_in_car_then_leave.timer().interval().write(0x1388);
            task_complex_scream_in_car_then_leave.timer().started().write_raw(1);
            let t = task_new(0x60);
            if t.is_null() { t } else { car_drive_ctor(t, GPtr::from_addr(task_complex_scream_in_car_then_leave.veh().bits().read() as usize), GPtr::NULL, 0) }
        }
        0x516 => {
            let intel = PedIntelligence::from(ped.intelligence().read());
            let w = wander_get_wander_task_by_ped_type(ped.into());
            TaskManager::from(intel.ptr().byte_add(4)).set_task(w.into(), 4, 0);
            GPtr::NULL
        }
        _ => GPtr::NULL,
    }
}

#[hook]
impl TaskComplexDestroyCarArmed {
    /// `CTaskComplexDestroyCarArmed::CalculateSearchPositionAndRanges(CPed*)` (0x628C80, `ret 4`): +0x14 the ped's position,
    /// +0x20 the vehicle's (+0x10), +0x2C their difference (vehicle − ped, floats), +0x48 its length (x² + y² + z² in x87
    /// order, rounded once); `info = CWeaponInfo::GetWeaponInfo(current weapon type, GetWeaponSkill())`, `r = range (+8) *
    /// [0x858B8C]` stored in +0x38, +0x40 = `max(r (x87) * [0x858C20], [0x858C98])` (`fcomp`, the constant wins only
    /// when strictly above), then +0x38 = `+0x38 * [0x858F14]`.
    #[hook(addr = 0x628C80, conv = thiscall, name = "CTaskComplexDestroyCarArmed::CalculateSearchPositionAndRanges",
           expect = "83 EC 0C 56 8B F1", route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn calculate_search_position_and_ranges(self, ped: Ped) {
        let pos = |e: GPtr<u8>| {
            let m = rd::<GPtr<u8>>(e, 0x14);
            if m.is_null() { e.byte_add(4) } else { m.byte_add(0x30) }
        };
        let pp = pos(ped.into());
        for k in 0..3isize {
            wr::<u32>(self.ptr(), 0x14 + 4 * k, rd::<u32>(pp, 4 * k));
        }
        let vp = pos(self.veh_to_destroy().read().into());
        for k in 0..3isize {
            wr::<u32>(self.ptr(), 0x20 + 4 * k, rd::<u32>(vp, 4 * k));
        }
        for k in 0..3isize {
            let d = f32_of(x(rd::<f32>(self.ptr(), 0x20 + 4 * k)).fsub_m(rd::<f32>(self.ptr(), 0x14 + 4 * k)));
            wr::<f32>(self.ptr(), 0x2C + 4 * k, d);
        }
        let (dx, dy, dz) = (self.ped_to_veh_dir_unnorm().x().read(), self.ped_to_veh_dir_unnorm().y().read(), self.ped_to_veh_dir_unnorm().z().read());
        let len = x(dx).fmul_m(dx).fadd(x(dy).fmul_m(dy)).fadd(x(dz).fmul_m(dz)).fsqrt();
        self.ped_veh_dist().write(f32_of(len));
        let slot = isize::from(ped.active_weapon_slot().read());
        let ty = rd::<u32>(ped.ptr(), 0x5A0 + slot * 0x1C);
        let skill = ped_get_weapon_skill(ped.into()) as u32;
        let info = weapon_info_get(ty as i32, (skill as i32) as u8);
        let r = x(rd::<f32>(info, 8)).fmul_m(rdata::HALF.get());
        self.weapon_range().write(f32_of(r));
        let v = r.fmul_m(rdata::NINE_TENTHS.get());
        let c = x(rdata::FOUR_FIFTHS.get());
        let v = if c.fcom(v) == Cmp::Greater { c } else { v };
        self.weapon_range_clamped().write(f32_of(v));
        self.weapon_range().write(f32_of(x(self.weapon_range().read()).fmul_m(rdata::ONE_AND_ONE_TENTH.get())));
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_DESTROY_CAR_ARMED_CALCULATE_SEARCH_POSITION_AND_RANGES,
    HOOK_TASK_COMPLEX_DESTROY_CAR_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_DRAG_PED_FROM_CAR_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_DESTROY_CAR_ARMED_CONSTRUCTOR,
    HOOK_SCREAM_IN_CAR_THEN_LEAVE_CREATE_SUB_TASK,
];
