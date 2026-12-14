//! `CTaskComplexLeaveCarAndFlee`'s constructor and `CreateNextSubTask` (batch `carjack-1`): a passenger of a jacked
//! car gets out and runs. Ported from the 1.0 US bytes (gta-reversed as a reading aid; the bytes win). Unverified
//! (docs/verify/HOWTO.md). Fields: +0xC vehicle, +0x10 door, +0x14 flee point, +0x20 flee delay, +0x24 wait for the
//! car to slow down.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::entity_register_reference;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::wander_get_wander_task_by_ped_type;
use crate::views::TaskManager;
use crate::views::PedIntelligence;
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata::MINUS_TWO;
use crate::views::TaskComplexLeaveCarAndFlee;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTaskComplexLeaveCarAndFlee::CreateSubTask(int32)` (0x63C0A0, `ret 4`)
    fn leave_car_and_flee_create_sub_task(t: GPtr<u8>, ty: u32) -> GPtr<u8> = thiscall 0x63C0A0 => unported;
}

/// `CModelInfo::ms_modelInfoPtrs`
const MODEL_INFO_PTRS: usize = 0xA9B0C8;

/// `CTaskComplexLeaveCarAndFlee::CTaskComplexLeaveCarAndFlee(CVehicle*, const CVector& fleePoint, int32 door, int32
/// delay, bool wait)` (0x63BF90, `ret 0x14`; entry `push -1; jmp` into the protection fragment 0x403A25, SEH frame):
/// `CTaskComplex()`, +0x10 door, vtable 0x86E8AC, +0xC vehicle, +0x14 the point, +0x20 delay, +0x24 the flag's low
/// byte; the vehicle, when set, a registered reference.
#[hook(addr = 0x63BF90, conv = thiscall, name = "CTaskComplexLeaveCarAndFlee::Constructor", expect = "6A FF E9 8E 7A DC FF",
       route = "L2", hazards = "heap-writes", recs = "carjack",
       note = "entry `push -1; jmp` into the protection fragment 0x403A25")]
pub fn leave_car_and_flee_ctor(this: GPtr<u8>, veh: GPtr<u8>, point: GPtr<u8>, door: u32, delay: u32, wait: u32) -> GPtr<u8> {
    let task_complex_leave_car_and_flee = TaskComplexLeaveCarAndFlee::from(this);
    task_complex_ctor(this.addr() as u32);
    task_complex_leave_car_and_flee.door().write(door as i32);
    task_complex_leave_car_and_flee.vtable().write(0x86E8AC);
    task_complex_leave_car_and_flee.veh().set_raw(veh);
    for k in 0..3isize {
        wr::<u32>(this, 0x14 + 4 * k, rd::<u32>(point, 4 * k));
    }
    task_complex_leave_car_and_flee.flee_delay_ms().write(delay as i32);
    task_complex_leave_car_and_flee.wait_for_car_to_slow_down().write_raw(wait as u8);
    if !veh.is_null() {
        entity_register_reference(veh.into(), this.byte_add(0xC));
    }
    this
}

/// `CTaskComplexLeaveCarAndFlee::CreateNextSubTask(CPed*)` (0x642390, `ret 4`). By the sub-task's type: leave car
/// (0x2C0): when the *ped's* vehicle (+0x58C) is a boat (+0x590 == 5) the flee point (+0x14) becomes its position plus
/// its forward vector times `bound radius * -2.0` (x/y products stored as floats, z kept in x87 precision), then
/// sub-task 0x384; otherwise 0x38E. 0x384 → 0x38E. 0x38E → `CreateSubTask(0x516)`, and the ped's primary default
/// task (slot 4) becomes `GetWanderTaskByPedType(ped)` (the intelligence read first). Any other type: NULL.
#[hook(addr = 0x642390, conv = thiscall, name = "CTaskComplexLeaveCarAndFlee::CreateNextSubTask", expect = "83 EC 0C 56 8B F1",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn leave_car_and_flee_create_next_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_leave_car_and_flee = TaskComplexLeaveCarAndFlee::from(this);
    match v_get_task_type(GPtr::<u8>::from(task_complex_leave_car_and_flee.sub_task().read())) {
        0x2C0 => {
            let v = ped.vehicle().get();
            if v.is_null() || rd::<u32>(v.ptr(), 0x590) != 5 {
                return leave_car_and_flee_create_sub_task(this, 0x38E);
            }
            let fwd = v.matrix().get().ptr().byte_add(0x10);
            let (fx, fy, fz) = (rd::<f32>(fwd, 0), rd::<f32>(fwd, 4), rd::<f32>(fwd, 8));
            let mi = g::<u32>(MODEL_INFO_PTRS + (v.model_index().read() as i16) as isize as usize * 4).read();
            let col = rd::<GPtr<u8>>(GPtr::from_addr(mi as usize), 0x14);
            let k = x(rd::<f32>(col, 0x24)).fmul_m(MINUS_TWO.get());
            let dx = f32_of(x(fx).fmul(k));
            let dy = f32_of(x(fy).fmul(k));
            let dz = k.fmul_m(fz);
            let m = v.matrix().get();
            let pos = if m.is_null() { v.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            task_complex_leave_car_and_flee.flee_point().x().write(f32_of(x(dx).fadd_m(rd::<f32>(pos, 0))));
            task_complex_leave_car_and_flee.flee_point().y().write(f32_of(x(dy).fadd_m(rd::<f32>(pos, 4))));
            task_complex_leave_car_and_flee.flee_point().z().write(f32_of(dz.fadd_m(rd::<f32>(pos, 8))));
            leave_car_and_flee_create_sub_task(this, 0x384)
        }
        0x384 => leave_car_and_flee_create_sub_task(this, 0x38E),
        0x38E => {
            let r = leave_car_and_flee_create_sub_task(this, 0x516);
            let intel = PedIntelligence::from(ped.intelligence().read());
            let w = wander_get_wander_task_by_ped_type(ped.into());
            TaskManager::from(intel.ptr().byte_add(4)).set_task(w.into(), 4, 0);
            r
        }
        _ => GPtr::NULL,
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[HOOK_LEAVE_CAR_AND_FLEE_CTOR, HOOK_LEAVE_CAR_AND_FLEE_CREATE_NEXT_SUB_TASK];
