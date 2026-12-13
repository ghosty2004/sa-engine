//! Car enter / exit task pieces the original executes under SA:MP 0.3.7 (`catalog/samp-priority.csv`):
//! `CTaskComplexEnterCar` constructor / destructor, `CTaskComplexEnterCarAsDriverTimed` constructor,
//! `CTaskComplexLeaveBoat::CreateSubTask`, the open / close door from outside constructors and destructor, the
//! vehicle anim group critical blend time helper and `CTaskComplexGotoDoorAndOpen::MakeAbortable` (PORT-AI-7).
//! Ported from the 1.0 US bytes (the exe wins over gta-reversed). Every call to another catalogued function goes
//! through `orig!` at the original address. Entries starting `push -1; jmp` go through protection islands that
//! only push the (decoded) SEH handler and jump back; the SEH frame has no Rust counterpart.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

/// `CVehicleAnimGroupData::m_vehicleAnimGroups` (0x94 bytes each)
const VEH_ANIM_GROUPS: u32 = 0xC1CDC0;
/// `CDefaultAnimCallback::DefaultAnimCB`
const DEFAULT_ANIM_CB: u32 = 0x4D1390;

use sa_anim::bindings::assoc_set_finish_callback;
use crate::bindings::line_up_dtor;
use crate::bindings::task_complex_dtor;
use sa_anim::bindings::vehicle_anim_group_get_group as veh_anim_group_get_group;
use crate::bindings::vehicle_clear_getting_in_flags;
use sa_core::bindings::car_set_ped_out_ctor;
use sa_core::bindings::crt_free_8214bd as crt_free;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_simple_dtor;
use crate::bindings::veh_anim_group_compute_critical_blend_time;
use crate::views::{TaskComplexEnterCar, TaskComplexEnterCarFlags, TaskComplexGotoDoorAndOpen};
use sa_core::view::View;
use crate::views::{TaskComplexEnterCarAsDriverTimed, TaskComplexLeaveBoat, TaskSimpleCarCloseDoorFromOutside, TaskSimpleCarOpenDoorFromOutside};
orig! {
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
}

/// Registers `slot`'s entity (if any) as a reference to `slot`.
fn register_if_set(slot: GPtr<u8>) {
    let e = rd::<GPtr<u8>>(slot, 0);
    if !e.is_null() {
        entity_register_reference(e.into(), slot);
    }
}

#[hook]
impl TaskComplexEnterCar {
    /// `CTaskComplexEnterCar::CTaskComplexEnterCar(CVehicle*, bool asDriver, bool quitAfterOpeningDoor, bool
    /// quitAfterDraggingPedOut, bool carryOnAfterFallingOff)` (0x63A220, `ret 0x14`): `CTaskComplex` base,
    /// `vtbl = 0x86E6F0`, the vehicle at +0xC (registered when set), flag byte +0x10 = the four flags in bits 0..3 over
    /// the old upper nibble, +0x14..+0x20 = 0, +0x24 = 6, bytes +0x28 / +0x29 / +0x3C / +0x44 = 0, +0x38 / +0x40 = 0,
    /// +0x48 = -1.0.
    #[hook(addr = 0x63A220, conv = thiscall, name = "CTaskComplexEnterCar::Constructor", expect = "6A FF 68 68 13 84 00",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, b1: u32, b2: u32, b3: u32, b4: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        let low = ((((b4 as u8 & 1) << 1 | (b3 as u8 & 1)) << 1 | (b2 as u8 & 1)) << 1) | (b1 as u8 & 1);
        let flags = low | (self.flags_10().read().bits() & 0xF0);
        self.vtable().write(0x86E6F0);
        self.car().write(veh.into());
        self.flags_10().write(TaskComplexEnterCarFlags::from_bits_retain(flags));
        for off in [0x14, 0x18, 0x1C, 0x20] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.move_state().write(6);
        self.num_getting_in_set().write(0);
        self.cam_movement_choice().write(0);
        self.line_up_utility().write(None);
        self.aborting().write(false);
        self.dragged_ped().write(None);
        self.door_flags_set().write(0);
        self.cruise_speed().write(-1.0);
        if !veh.is_null() {
            entity_register_reference(veh.into(), self.car().ptr());
        }
        self.ptr()
    }

    /// `CTaskComplexEnterCar::~CTaskComplexEnterCar` (0x63DFA0; entry through the island 0x401148): drops the vehicle
    /// reference, destroys and frees the line-up utility (+0x38), takes the task's passenger count (+0x28) off the
    /// vehicle's byte +0x485 and clears its getting-in flags (+0x44), then the `CTaskComplex` destructor.
    #[hook(addr = 0x63DFA0, conv = thiscall, name = "CTaskComplexEnterCar::Destructor", expect = "6A FF E9 A1 31 DC FF",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn destructor(self) {
        self.vtable().write(0x86E6F0);
        let slot = self.car().ptr();
        let v = rd::<GPtr<u8>>(slot, 0);
        if !v.is_null() {
            entity_clean_up_old_reference(v.into(), slot.cast::<u8>());
        }
        let lu = GPtr::<u8>::from(self.line_up_utility().read());
        if !lu.is_null() {
            line_up_dtor(lu);
            crt_free(lu);
        }
        let v = rd::<GPtr<u8>>(slot, 0);
        if !v.is_null() {
            wr::<u8>(v, 0x485, rd::<u8>(v, 0x485).wrapping_sub(self.num_getting_in_set().read()));
            vehicle_clear_getting_in_flags(rd::<GPtr<u8>>(slot, 0), u32::from(self.door_flags_set().read()));
        }
        task_complex_dtor(self.ptr());
    }
}

#[hook]
impl TaskComplexEnterCarAsDriverTimed {
    /// `CTaskComplexEnterCarAsDriverTimed::CTaskComplexEnterCarAsDriverTimed(CVehicle*, int32 time)` (0x63AD70,
    /// `ret 8`; entry through the island 0x40A4B9): `CTaskComplex` base, vehicle +0xC (registered when set), time
    /// +0x10, `vtbl = 0x86E720`, +0x14 = 6, +0x18 / +0x1C = 0, bytes +0x20 / +0x21 = 0.
    #[hook(addr = 0x63AD70, conv = thiscall, name = "CTaskComplexEnterCarAsDriverTimed::Constructor", expect = "6A FF E9 42 F7 DC FF",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, time: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.veh().write(veh.into());
        self.enter_max_interval().write(time as i32);
        self.vtable().write(0x86E720);
        self.move_state().write(6);
        self.enter_began_timer().start_time().write(0);
        self.enter_began_timer().interval().write(0);
        self.enter_began_timer().started().write(false);
        self.enter_began_timer().stopped().write(false);
        register_if_set(self.veh().ptr());
        self.ptr()
    }
}

#[hook]
impl TaskComplexLeaveBoat {
    /// `CTaskComplexLeaveBoat::CreateSubTask(int32)` (0x63BC50, `ret 4`): 0x330 → `CTaskSimpleCarSetPedOut(vehicle
    /// +0xC, door 0, true)`; anything else or a full pool → null.
    #[hook(addr = 0x63BC50, conv = thiscall, name = "CTaskComplexLeaveBoat::CreateSubTask", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn create_sub_task(self, ty: i32) -> GPtr<u8> {
        if ty != 0x330 {
            return GPtr::NULL;
        }
        let t = task_new(0x18);
        if t.is_null() {
            return t;
        }
        car_set_ped_out_ctor(t, self.veh().get().ptr(), 0, 1)
    }
}

#[hook]
impl TaskSimpleCarOpenDoorFromOutside {
    /// `CTaskSimpleCarOpenDoorFromOutside::CTaskSimpleCarOpenDoorFromOutside(CVehicle*, int32 door,
    /// CTaskUtilityLineUpPedWithCar*, bool)` (0x645E50, `ret 0x10`): `CTaskSimple` base, door +0x14, `vtbl =
    /// 0x86EC9C`, byte +8 = 0, +0xC = 0, vehicle +0x10 (registered when set), the flag byte +0x18, byte +0x19 = 0, the
    /// line-up +0x1C, +0x20 = 0.
    #[hook(addr = 0x645E50, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::Constructor", expect = "6A FF 68 F8 23 84 00",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, door: u32, lineup: u32, b: u32) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        self.door().write(door as i32);
        self.vtable().write(0x86EC9C);
        self.finished().write(false);
        self.anim().write(None);
        self.veh().write(veh.into());
        self.disallow_player_driver_to_exit_car().write_raw(b as u8);
        self.has_set_player_can_exit_car_flag().write(false);
        self.line_up_task().bits().write(lineup);
        self.door_open_angle_ratio().write(0.0);
        if !veh.is_null() {
            entity_register_reference(veh.into(), self.veh().ptr());
        }
        self.ptr()
    }

    /// `CTaskSimpleCarOpenDoorFromOutside::~CTaskSimpleCarOpenDoorFromOutside` (0x645EE0): drops the vehicle reference,
    /// gives a playing association (+0xC) the default finish callback, and when +0x19 is set clears it and sets the
    /// player ped's flag 0x4000000 (+0x474); then the `CTaskSimple` destructor.
    #[hook(addr = 0x645EE0, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::Destructor", expect = "6A FF 68 18 24 84 00",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn destructor(self) {
        self.vtable().write(0x86EC9C);
        let slot = self.veh().ptr();
        let v = rd::<GPtr<u8>>(slot, 0);
        if !v.is_null() {
            entity_clean_up_old_reference(v.into(), slot.cast::<u8>());
        }
        let a = self.anim().get().ptr();
        if !a.is_null() {
            assoc_set_finish_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        if self.has_set_player_can_exit_car_flag().read() {
            self.has_set_player_can_exit_car_flag().write(false);
            let p = find_player_ped(-1);
            wr::<u32>(p, 0x474, rd::<u32>(p, 0x474) | 0x400_0000);
        }
        task_simple_dtor(self.ptr());
    }
}

#[hook]
impl TaskSimpleCarCloseDoorFromOutside {
    /// `CTaskSimpleCarCloseDoorFromOutside::CTaskSimpleCarCloseDoorFromOutside(CVehicle*, int32 door,
    /// CTaskUtilityLineUpPedWithCar*)` (0x6464F0, `ret 0xC`; entry through the island 0x406F6C): `CTaskSimple` base,
    /// door +0x14, `vtbl = 0x86ED2C`, byte +8 = 0, +0xC = 0, vehicle +0x10 (registered when set), line-up +0x18.
    #[hook(addr = 0x6464F0, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromOutside::Constructor", expect = "6A FF E9 75 0A DC FF",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, door: u32, lineup: u32) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        self.door().write(door);
        self.vtable().write(0x86ED2C);
        self.has_finished().write(false);
        self.anim().write(None);
        self.veh().write(veh.into());
        self.line_up_task().bits().write(lineup);
        if !veh.is_null() {
            entity_register_reference(veh.into(), self.veh().ptr());
        }
        self.ptr()
    }
}

/// `FUN_0064e4b0(int32 animGroup, int32 animId)` (0x64E4B0, cdecl; continues through the island 0x40107D, which
/// only scales the group index by 0x94): `GetGroup(animId)` on the vehicle anim group (result unused), then ST0 =
/// its `ComputeCriticalBlendTime(animId)`.
#[hook(addr = 0x64E4B0, conv = cdecl, name = "FUN_0064e4b0", expect = "56 8B 74 24 08",
       route = "L2", hazards = "none", recs = "car-ai")]
pub fn veh_anim_critical_blend_time(group: u32, anim: u32) -> X87 {
    let g: GPtr<u8> = GPtr::from_addr(group.wrapping_mul(0x94).wrapping_add(VEH_ANIM_GROUPS) as usize);
    veh_anim_group_get_group(g, anim as i32);
    X87::from_f64_exact(veh_anim_group_compute_critical_blend_time(g, anim))
}

#[hook]
impl TaskComplexGotoDoorAndOpen {
    /// `CTaskComplexGotoDoorAndOpen::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x66BC80, `ret 0xC`): only
    /// urgent aborts (priority 2) pass on to the sub-task (tail jump; the original rewrites its priority slot with the
    /// same 2); otherwise AL = 0.
    #[hook(addr = 0x66BC80, conv = thiscall, name = "CTaskComplexGotoDoorAndOpen::MakeAbortable", expect = "83 7C 24 08 02",
           route = "L2", hazards = "ax-al-return", recs = "car-ai")]
    pub fn make_abortable(self, ped: GPtr<u8>, priority: i32, event: u32) -> u8 {
        if priority != 2 {
            return 0;
        }
        v_make_abortable(self.sub_task().get().ptr(), ped, 2, event)
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_ENTER_CAR_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_ENTER_CAR_DESTRUCTOR,
    HOOK_TASK_COMPLEX_ENTER_CAR_AS_DRIVER_TIMED_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_LEAVE_BOAT_CREATE_SUB_TASK,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_DESTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_OUTSIDE_CONSTRUCTOR,
    HOOK_VEH_ANIM_CRITICAL_BLEND_TIME,
    HOOK_TASK_COMPLEX_GOTO_DOOR_AND_OPEN_MAKE_ABORTABLE,
];
