//! WRITER-NATIVE (batch `native-12`): the `CTaskSimpleCarWaitToSlowDown` constructor (0x646990) and the
//! destructor body 0x46F690 of the `CTaskSimpleCarDrive`-derived task with vtable 0x859E50, reached by the
//! road-rage / leave-car sequences on the native walk. Ported from the 1.0 US bytes.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::car_drive_dtor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_world::bindings::ped_set_ped_position_in_car;
use crate::bindings::task_simple_dtor;
use crate::bindings::task_new as task_new_c;
use crate::bindings::task_simple_ctor;
use crate::views::TaskSimpleCarWaitToSlowDown;
use sa_core::view::View;
orig! {
    /// `CEvent::GetEventType()` (vtable slot 4)
    fn event_get_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
}

#[hook]
impl TaskSimpleCarWaitToSlowDown {
    /// `CTaskSimpleCarWaitToSlowDown::CTaskSimpleCarWaitToSlowDown(CVehicle*, int32 slowType)` (0x646990, `ret 8`,
    /// SEH frame): `CTaskSimple` base, vtable 0x86ED98, +8 = vehicle, +0x10 = slow type; `RegisterReference(&+8)` with
    /// a vehicle. Returns `this`.
    #[hook(addr = 0x646990, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::Constructor",
           expect = "6A FF 68 B8 25 84 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk,car-ai")]
    pub fn constructor(self, veh: GPtr<u8>, slow_type: u32) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        self.vtable().write(0x86_ED98);
        self.target_vehicle().write(veh.into());
        self.slow_type().write(slow_type as i32);
        if !veh.is_null() {
            entity_register_reference(veh.into(), self.target_vehicle().ptr());
        }
        self.ptr()
    }
}

/// The destructor body 0x46F690 of the task with vtable 0x859E50 (a `CTaskSimpleCarDrive` re-tabled by the
/// seek / road-rage code): sets its vtable and tail-jumps to `CTaskSimpleCarDrive`'s destructor body 0x63C460.
#[hook(addr = 0x46F690, conv = thiscall, name = "FUN_0046f690",
       expect = "C7 01 50 9E 85 00 E9",
       route = "L2", hazards = "heap-writes", recs = "grove-walk,car-ai")]
pub fn car_drive_derived_dtor(this: GPtr<u8>) {
    let task_simple_car_wait_to_slow_down = TaskSimpleCarWaitToSlowDown::from(this);
    task_simple_car_wait_to_slow_down.vtable().write(0x85_9E50);
    car_drive_dtor(this);
}

#[hook]
impl TaskSimpleCarWaitToSlowDown {
    /// `CTaskSimpleCarWaitToSlowDown::Clone()` (0x649CB0, SEH frame): `operator new(0x14)`, then the constructor
    /// with +8 (vehicle) and +0x10 (slow type). Taken from PORT-AI-8's generated clone (ai7-4).
    #[hook(addr = 0x649CB0, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::Clone", expect = "6A FF 68 FB 2C 84 00",
           route = "L2", hazards = "none")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new_c(0x14);
        if t.is_null() {
            return t;
        }
        TaskSimpleCarWaitToSlowDown::from(t).constructor_port(self.target_vehicle().get().ptr(), self.slow_type().read() as u32)
    }

    /// `CTaskSimpleCarWaitToSlowDown::~CTaskSimpleCarWaitToSlowDown()` (0x646A00, SEH frame, no `delete`): vtable
    /// 0x86ED98, `CleanUpOldReference(&+8)` with a vehicle, then the `CTaskSimple` destructor (PORT-AI-8, ai7-3).
    #[hook(addr = 0x646A00, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::Destructor", expect = "6A FF 68 D8 25 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn destructor(self) {
        self.vtable().write(0x86_ED98);
        let v = self.target_vehicle().get().ptr();
        if !v.is_null() {
            entity_clean_up_old_reference(v.into(), self.target_vehicle().ptr());
        }
        task_simple_dtor(self.ptr());
    }

    /// `CTaskSimpleCarWaitToSlowDown::GetTaskType()` (0x6469F0): 0x329 (PORT-AI-8, ai7-3).
    #[hook(addr = 0x6469F0, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::GetTaskType", expect = "B8 29 03 00 00",
           route = "L2", hazards = "none")]
    pub fn task_type(self) -> u32 {
        0x329
    }

    /// `CTaskSimpleCarWaitToSlowDown::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x646A60, `ret 0xC`, bool
    /// in AL): immediate (2) aborts; urgent (1) aborts only for a damage event (type 9) with +0x40 and +0xC set;
    /// otherwise +0x10 = 2 (finish) and false (PORT-AI-8, ai7-3).
    #[hook(addr = 0x646A60, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::MakeAbortable", expect = "8B 44 24 08 83 F8 02",
           route = "L2", hazards = "ax-al-return,heap-writes")]
    pub fn make_abortable(self, _ped: GPtr<u8>, prio: i32, ev: GPtr<u8>) -> u8 {
        if prio == 2 {
            return 1;
        }
        if prio == 1 && !ev.is_null() && event_get_type(ev) == 9 && rd::<u8>(ev, 0x40) != 0 && rd::<u8>(ev, 0xC) != 0 {
            return 1;
        }
        self.slow_type().write(2);
        0
    }

    /// `CTaskSimpleCarWaitToSlowDown::SetPedPosition(CPed*)` (0x646AB0, `ret 4`): `SetPedPositionInCar` with a
    /// vehicle (+8); true (PORT-AI-8, ai7-3).
    #[hook(addr = 0x646AB0, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::SetPedPosition", expect = "8B 41 08 85 C0",
           route = "L2", hazards = "ax-al-return")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        if !self.target_vehicle().get().ptr().is_null() {
            ped_set_ped_position_in_car(ped);
        }
        1
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_CONSTRUCTOR,
    HOOK_CAR_DRIVE_DERIVED_DTOR,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_CLONE_TASK,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_DESTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_TASK_TYPE,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_SET_PED_POSITION,
];
