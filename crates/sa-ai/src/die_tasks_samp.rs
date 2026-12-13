//! `CTaskSimpleDie::StartAnim` / `ProcessPed` and `CTaskComplexEnterCar::GetCameraAvoidVehicle`, executed by the
//! original under SA:MP 0.3.7 (`catalog/samp-priority.csv`) (PORT-AI-7). Ported from the 1.0 US bytes (the exe wins
//! over gta-reversed). Every call to another catalogued function goes through `orig!` at the original address.
//!
//! `CTaskSimpleDie`: +8 anim group, +0xC anim id, +0x10 anim hierarchy (or null), +0x14 anim flags, +0x18 blend
//! delta, +0x1C anim speed, +0x20 flags (bit 0 finished, bit 1 death event sent), +0x24 the association.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::TaskComplexDieFlags;
use sa_anim::views::PedIkFlags;
use sa_world::views::PedFlags;
use sa_core::views::EntityFlags;
use sa_anim::views::AnimFlags;
use sa_world::views::Vehicle;
use sa_world::views::PedFlags4;

/// `CTaskSimpleDie::FinishAnimDieCB`
const DIE_CB: u32 = 0x62FC10;

use sa_world::bindings::anim_blend_animation;
use sa_stream::bindings::anim_blend_animation_hier;
use sa_anim::bindings::assoc_set_finish_callback;
use crate::bindings::death_dtor as event_death_dtor;
use crate::bindings::simple_die_ctor;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::intel_clear_tasks;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::ped_set_ped_state;
use sa_world::bindings::ped_stop_non_partial_anims;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::vector_mul_scalar as vector_mul;
use crate::bindings::event_death_ctor;
use crate::views::EventGroup;
use crate::views::{TaskComplexDie, TaskComplexEnterCar, TaskSimpleDie, TaskSimpleDieFlags};
use sa_core::view::View;
use sa_core::rdata;
use sa_world::views::Ped;
orig! {
    /// `CTask::GetSubTask` (vtable +8)
    fn v_sub_task(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x8 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CPed::ClearAll` (0x5E5320)
    fn ped_clear_all(p: GPtr<u8>) = thiscall 0x5E5320 => unported;
    /// `CTaskSimpleDie::StartAnim(CPed*)` (0x637520, `ret 4`)
    fn o_die_start_anim(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x637520 => unported;
    /// `CTaskComplexDie::SayDeathSample(CPed*)` (0x630100, `ret 4`)
    fn o_say_death_sample(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x630100 => unported;
    /// `CTaskSimpleDrown::CTaskSimpleDrown` (0x62FEC0)
    fn drown_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x62FEC0 => unported;
    /// `CTaskComplexFallToDeath::CTaskComplexFallToDeath(int32 dir, const CVector&, bool, bool)` (0x679040,
    /// `ret 0x10`)
    fn fall_to_death_ctor(t: GPtr<u8>, dir: u32, v: GPtr<u8>, a: u32, b: u32) -> GPtr<u8> = thiscall 0x679040 => unported;
}

#[hook]
impl TaskSimpleDie {
    /// `CTaskSimpleDie::StartAnim(CPed*)` (0x637520, `ret 4`): blends the death anim (from the hierarchy +0x10 with
    /// flags +0x14 when set, else group +8 / anim +0xC) at delta +0x18, keeps it (+0x24) with `FinishAnimDieCB`, clears
    /// association flag bit 3 (+0x2E), applies a positive speed (+0x1C, `test ah, 0x41; jne`), then `ClearAll`, health
    /// (+0x540) = 0, `StopNonPartialAnims` and the death time (+0x750) = now.
    #[hook(addr = 0x637520, conv = thiscall, name = "CTaskSimpleDie::StartAnim", expect = "56 8B F1 8B 46 10",
           route = "L2", hazards = "heap-writes", recs = "weapon-combat")]
    pub fn start_anim(self, ped: Ped) {
        let hier = self.hierarchy().bits().read();
        let delta = self.blend_delta().bits().read();
        let clump = ped.rw_object().bits().read();
        let a = if hier != 0 {
            anim_blend_animation_hier(GPtr::from_addr(clump as usize), GPtr::from_addr(hier as usize), self.anim_flags().read() as u32, f32::from_bits(delta))
        } else {
            anim_blend_animation(GPtr::from_addr(clump as usize), self.group_id().read() as u32, self.id().read() as u32, f32::from_bits(delta))
        };
        self.association().write(a.into());
        assoc_set_finish_callback(a, DIE_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        let a = self.association().get();
        a.flags().byte_remove(AnimFlags::IS_FINISH_AUTO_REMOVE);
        if !x(self.speed().read()).fcom(x(rdata::ZERO.get())).test_any(0x41) {
            self.association().get().speed().bits().write(self.speed().bits().read());
        }
        ped_clear_all(ped.ptr());
        ped.health().write(0.0);
        ped_stop_non_partial_anims(ped.ptr());
        ped.death_time_ms().write((sa_core::timer::TIME_MS.get()) as i32);
    }

    /// `CTaskSimpleDie::ProcessPed(CPed*)` (0x6397E0, `ret 4`): always AL = 0. Sets ped flag 8 (+0x528). While the anim
    /// is not finished (and the anim id is not 0xBF) it starts the anim once and sets ped state 0x36. Afterwards it
    /// sets +0x478 bit 0x20 and, once, when the ped is settled (physical flags +0x40 bit 0x100 or 0x2000, not on the
    /// ground (+0x1C bit 0), or standing on a non-player entity +0x568 without its flag 4), adds a stack `CEventDeath`
    /// (drowning = anim 0x8C; Rust local, the bool passed zero-extended where the original pushes ECX with `this`'s
    /// upper bytes) to the ped's event group, marks it sent (+0x20 bit 1) and clears +0x478 bit 0x20.
    #[hook(addr = 0x6397E0, conv = thiscall, name = "CTaskSimpleDie::ProcessPed", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "weapon-combat")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
        if self.flags().read().bits() & 1 == 0 && self.id().read() as u32 != 0xBF {
            if !self.association().is_some() {
                o_die_start_anim(self.ptr(), ped);
                ped_set_ped_state(ped, 0x36);
            }
            return 0;
        }
        ped_view.ped_flags4().update(|f| f | PedFlags4::IS_DYING_STUCK);
        if self.flags().read().bits() & 2 != 0 {
            return 0;
        }
        let pf = ped_view.physical_flags().read().bits();
        let fire = if pf & 0x100 != 0 || !ped_view.flags().byte_intersects(EntityFlags::USES_COLLISION) || pf & 0x2000 != 0 {
            true
        } else if !ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING) {
            false
        } else {
            let on = GPtr::<u8>::from(ped_view.standing_on_entity().read());
            on.is_null() || ped_is_player(ped) != 0 || rd::<u8>(GPtr::<u8>::from(ped_view.standing_on_entity().read()), 0x40) & 4 != 0
        };
        if fire {
            let mut ev = [0u32; 8];
            let e: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
            event_death_ctor(e, u32::from(self.id().read() as u32 == 0x8C));
            EventGroup::from(ped_view.intelligence().read().byte_add(0x68)).add(e.into(), 0);
            self.flags().write(TaskSimpleDieFlags::from_bits_retain(self.flags().read().bits() | 2));
            ped_view.ped_flags4().update(|f| f - PedFlags4::IS_DYING_STUCK);
            event_death_dtor(e);
        }
        0
    }
}

#[hook]
impl TaskComplexEnterCar {
    /// `CTaskComplexEnterCar::GetCameraAvoidVehicle` (0x63A690): the vehicle (+0xC) while the sub-task (fetched twice)
    /// is one of the door / seat / get-in / set-out types (0x2C0, 0x322..0x324, 0xCB, 0x331, 0x334, 0x330, 0x2CB,
    /// 0x2CF, 0x327, 0x325, 0x328, 0x321, 0x32C, 0x32B); else null.
    #[hook(addr = 0x63A690, conv = thiscall, name = "CTaskComplexEnterCar::GetCameraAvoidVehicle", expect = "56 8B F1 8B 46 0C",
           route = "L2", hazards = "none", recs = "car-ai")]
    pub fn get_camera_avoid_vehicle(self) -> u32 {
        if !self.car().is_some() || v_sub_task(self.ptr()).is_null() {
            return 0;
        }
        let ty = v_task_type(v_sub_task(self.ptr()));
        const TYPES: [i32; 16] = [0x2C0, 0x322, 0x323, 0x324, 0xCB, 0x331, 0x334, 0x330, 0x2CB, 0x2CF, 0x327, 0x325,
                                  0x328, 0x321, 0x32C, 0x32B];
        if TYPES.contains(&ty) { self.car().bits().read() } else { 0 }
    }
}

#[hook]
impl TaskComplexDie {
    /// `CTaskComplexDie::CreateFirstSubTask(CPed*)` (0x6302D0, `ret 4`): says the death sample, then: a drowning death
    /// (weapon 0x35) of a ped in a vehicle (+0x46C bit 0x100, +0x478 bit 7 clear) that is not a boat type 3 / 4
    /// (+0x594) leaves the car (`CTaskComplexLeaveCar(veh, 0, 0, false, true)`); otherwise ped state 0x36, the primary
    /// tasks are cleared (`ClearTasks(false, true)`), and the sub-task is: in a vehicle the 0x1C-byte die-in-car task
    /// (`vtbl = 0x86DE04`, weapon at +0xC), for 0x35 `CTaskSimpleDrown`, when falling (+0x20 bit 1)
    /// `CTaskComplexFallToDeath(+0x24, dir, (+0x20 >> 2) & 0xFFFFFF01, false)` with dir by +0x24: 0 the ped's forward,
    /// 1 -right, 2 -forward, 3 right (any other value passes the original's uninitialised stack vector; zeros here), else
    /// `CTaskSimpleDie(+0x10, +0x14, +0x18, +0x1C)`. Null when the pool is full.
    #[hook(addr = 0x6302D0, conv = thiscall, name = "CTaskComplexDie::CreateFirstSubTask", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes,uninit-locals", recs = "weapon-combat")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        o_say_death_sample(self.ptr(), ped.ptr());
        let weapon = self.weapon_type().read() as u32;
        if weapon == 0x35 && ped.ped_flags().read().bits() & 0x100 != 0 && ped.ped_flags4().byte(0).read() & 0x80 == 0 {
            let veh = ped.vehicle().get().ptr();
            let boat = !veh.is_null() && matches!(Vehicle::from(veh).sub_kind().raw().read() as u32, 3 | 4);
            if !boat {
                let t = task_new(0x34);
                return if t.is_null() { t } else { leave_car_ctor(t, ped.vehicle().get().ptr(), 0, 0, 0, 1) };
            }
        }
        ped_set_ped_state(ped.ptr(), 0x36);
        intel_clear_tasks(ped.intelligence().read(), 0, 1);
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            let t = task_new(0x1C);
            if t.is_null() {
                return t;
            }
            let w = self.weapon_type().read() as u32;
            task_complex_ctor(t.addr() as u32);
            wr::<u32>(t, 0xC, w);
            wr::<u32>(t, 0, 0x86DE04);
            wr::<u32>(t, 0x10, 0);
            wr::<u32>(t, 0x14, 0);
            wr::<u8>(t, 0x18, 0);
            wr::<u8>(t, 0x19, 0);
            return t;
        }
        if self.weapon_type().read() as u32 == 0x35 {
            let t = task_new(0x2C);
            return if t.is_null() { t } else { drown_ctor(t) };
        }
        if self.flags().byte_intersects(TaskComplexDieFlags::FALLING_TO_DEATH) {
            let m = ped.matrix().get().ptr();
            let mut v = [0u32; 3];
            let copy = |src: GPtr<u8>, v: &mut [u32; 3]| {
                for (k, d) in v.iter_mut().enumerate() {
                    *d = rd::<u32>(src, k as isize * 4);
                }
            };
            match rd::<u32>(self.ptr(), 0x24) {
                0 => copy(m.byte_add(0x10), &mut v),
                1 | 2 => {
                    let mut tmp = [0u32; 3];
                    let tp: GPtr<u8> = GPtr::from_raw(tmp.as_mut_ptr()).cast();
                    let src = if rd::<u32>(self.ptr(), 0x24) == 1 { m } else { m.byte_add(0x10) };
                    let r = vector_mul(tp, src, f32::from_bits(0xBF80_0000));
                    copy(r, &mut v);
                }
                3 => copy(m, &mut v),
                _ => {}
            }
            let t = task_new(0x24);
            if t.is_null() {
                return t;
            }
            let flag = (self.flags().read().bits() >> 2) & 0xFFFF_FF01;
            let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
            return fall_to_death_ctor(t, rd::<u32>(self.ptr(), 0x24), vp, flag, 0);
        }
        let t = task_new(0x28);
        if t.is_null() {
            return t;
        }
        simple_die_ctor(t, self.anim_group().read() as u32, self.anim_id().read() as u32, self.blend_delta().bits().read(), self.anim_speed().bits().read())
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_DIE_START_ANIM,
    HOOK_TASK_SIMPLE_DIE_PROCESS_PED,
    HOOK_TASK_COMPLEX_ENTER_CAR_GET_CAMERA_AVOID_VEHICLE,
    HOOK_TASK_COMPLEX_DIE_CREATE_FIRST_SUB_TASK,
];
