//! `CTaskSimpleHoldEntity::ProcessPed` (batch `mvpm-ai-2`): the shared per-frame body of the hold, pick-up and put-down
//! entity tasks. Ported from the 1.0 US bytes (gta-reversed `TaskSimpleHoldEntity.cpp` as a reading aid; the bytes
//! win: only the put-down task makes the secondary hold task abortable). Unverified (docs/verify/HOWTO.md).
//!
//! Layout (from the bytes): +8 held entity, +0xC offset (CVector), +0x1C heading, +0x20 animation id (0xBF none),
//! +0x24 animation group, +0x30 animation hierarchy, +0x34 u8 entity dropped, +0x35 u8 entity requires processing,
//! +0x36 u8 no drop at animation end, +0x38 animation association; pick-up task: +0x3C move-until progress, +0x40
//! pick-up offset (CVector2D used).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::entity_register_reference;
use sa_core::bindings::matrix_mul_vec;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::event_script_command_dtor;
use sa_world::bindings::get_pad_from_player as player_get_pad;
use sa_world::bindings::hold_entity_drop_entity as hold_drop_entity;
use sa_world::bindings::pad_exit_vehicle_just_down;
use sa_world::bindings::physical_add_to_moving_list;
use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::vector_sub;
use sa_world::bindings::event_script_command_ctor;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_task_make_abortable(t: GPtr<u8>, p: GPtr<u8>, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CPhysical::SetIsStatic(bool)` (vtable +0x10, `ret 4`)
    fn v_set_is_static(e: GPtr<u8>, b: u32) = thiscall vslot 0x10 => unported;
    /// `CTaskSimplePutDownEntity::CTaskSimplePutDownEntity()` (0x691990)
    fn put_down_entity_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x691990 => unported;
    impl TaskSimpleHoldEntity {
        /// `CTaskSimpleHoldEntity::ChoosePutDownHeight(CPed*)` (0x693440, `ret 4`)
        pub fn choose_put_down_height(self, ped: Ped) = thiscall 0x693440 => unported;
        /// `CTaskSimpleHoldEntity::ReleaseEntity()` (0x6916E0)
        pub fn release_entity(self) = thiscall 0x6916E0 => unported;
        /// `CTaskSimpleHoldEntity::StartAnim(CPed*)` (0x692FF0, `ret 4`)
        pub fn start_anim(self, ped: Ped) = thiscall 0x692FF0 => unported;
    }
}

/// `CTimer::ms_fTimeStep` (0xB7CB5C)
const TIME_STEP: usize = 0xB7CB5C;
/// 0.1f (0x870A64): the pick-up approach scale
const K_TENTH: usize = 0x870A64;
/// 0.0f (0x858B50)
const K_ZERO: usize = 0x858B50;

use sa_world::world::common::entity_pos;
use crate::views::{EventGroup, TaskManager};
use crate::views::TaskSimpleHoldEntity;
use sa_core::views::EntityFlags;
use sa_world::views::Ped;
use sa_core::view::View;
fn secondary(ped: GPtr<u8>) -> GPtr<u8> {
    let ped_view = Ped::from(ped);
    GPtr::<u8>::from(TaskManager::from(ped_view.intelligence().read().byte_add(4)).get_task_secondary(4))
}

#[hook]
impl TaskSimpleHoldEntity {
    /// `CTaskSimpleHoldEntity::ProcessPed(CPed*)` (0x693C40, thiscall, `ret 4`), AL.
    ///
    /// When +0x35 is set it is cleared first. A put-down task (type 0x135) without entity, hierarchy and group takes over
    /// the entity of a secondary (slot 4) hold task (type 0x133, entity and group set; the secondary is fetched again for
    /// each test): entity + registered reference, the offset (three dwords), animation id 0x13F, the group,
    /// `ChoosePutDownHeight(ped)` and `ReleaseEntity()` on the hold task; otherwise the dropped flag is set. Then without an
    /// entity, or when dropped, the dropped flag is set; else the entity loses its uses-collision bit (+0x1C bit 0); an
    /// object (type 4 in +0x36 & 7) that is static (+0x1C bit 2 or bit 18) gets `SetIsStatic(false)` and
    /// `AddToMovingList()`, and every object gets +0x40 |= 0x2000000 and +0xB8 = 0; the heading (+0x1C) becomes
    /// `atan2(-forward.x, forward.y) - ped rotation (+0x558)` (FPATAN), or `placement heading - ped rotation` without a matrix.
    ///
    /// A dropped task returns 1. With an animation (id != 0xBF or a hierarchy): no association → `StartAnim(ped)`; an
    /// association whose blend delta (+0x1C) is below 0 → `DropEntity(ped, true)` unless +0x36. Then with an entity, by task
    /// type: hold (0x133) in a carry group (0x51..0x53) of a player whose pad has `ExitVehicleJustDown()` → a new
    /// `CTaskSimplePutDownEntity` (task pool, NULL when that fails) in a stack `CEventScriptCommand(3, task, false)` added to
    /// the ped's event group, then the event destructor; pick-up (0x134) while the association is missing or its time
    /// (+0x20) is below +0x3C, with a pick-up offset (x or y non-zero): `p = entity matrix * offset - ped position`
    /// (x, y stored as f32, z kept on the FPU for the first product), `shift.x (+0x4D8) += ((p.z*R.z + p.y*R.y) + p.x*R.x)
    /// / timeStep * 0.1` and `shift.y (+0x4DC)` the same with the forward row (the ped matrix is read without a null
    /// check), and the aiming rotation (+0x55C) = `atan2(-d.x, d.y)` of `entity position - ped position` (`VectorSub`);
    /// put-down (0x135): the secondary hold task (type 0x133) gets `MakeAbortable(ped, 1, NULL)`. Returns 0.
    #[hook(addr = 0x693c40, conv = thiscall, name = "CTaskSimpleHoldEntity::ProcessPed", expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "x87-transcendental,heap-writes,stack-residue", recs = "grove-walk",
           note = "two FPATANs (sa_math::x87 model); the CEventScriptCommand and the transformed vectors live on the Rust stack; AL result with the upper EAX bytes of the last callee")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.entity_requires_processing().read_raw() != 0 {
            self.entity_requires_processing().write_raw(0);
            if v_task_type(self.into()) == 0x135
                && self.entity_to_hold().bits().read() == 0
                && self.anim_blend_hierarchy().bits().read() == 0
                && self.anim_group_id().read() as u32 == 0
            {
                let mut taken = false;
                if !secondary(ped.into()).is_null() && v_task_type(secondary(ped.into())) == 0x133 {
                    let h = secondary(ped.into());
                    if !h.is_null() {
                        let e = rd::<GPtr<u8>>(h, 8);
                        if !e.is_null() && rd::<u32>(h, 0x24) != 0 {
                            self.entity_to_hold().write(e.into());
                            entity_register_reference(e.into(), self.ptr().byte_add(8));
                            for k in 0..3 {
                                wr::<u32>(self.ptr(), 0xC + 4 * k, rd::<u32>(h, 0xC + 4 * k));
                            }
                            self.anim_id().write(0x13f);
                            self.anim_group_id().write((rd::<u32>(h, 0x24)) as i32);
                            self.choose_put_down_height(ped);
                            TaskSimpleHoldEntity::from(h).release_entity();
                            taken = true;
                        }
                    }
                }
                if !taken {
                    self.entity_dropped().write_raw(1);
                }
            }
            let e = self.entity_to_hold().get();
            if e.is_null() || self.entity_dropped().read_raw() != 0 {
                self.entity_dropped().write_raw(1);
            } else {
                e.flags().write(EntityFlags::from_bits_retain(e.flags().read().bits() & 0xFFFF_FFFE));
                let e = self.entity_to_hold().get();
                if rd::<u8>(e.ptr(), 0x36) & 7 == 4 {
                    let f = e.flags().read().bits();
                    if f & 4 != 0 || f & 0x40000 != 0 {
                        v_set_is_static(e.into(), 0);
                        physical_add_to_moving_list(self.entity_to_hold().read().into());
                    }
                    let e2 = self.entity_to_hold().get();
                    wr::<u32>(e2.ptr(), 0x40, rd::<u32>(e2.ptr(), 0x40) | 0x200_0000);
                    wr::<u8>(self.entity_to_hold().get().ptr(), 0xB8, 0);
                }
                let e = self.entity_to_hold().get();
                let m = e.matrix().get();
                let a = if m.is_null() {
                    x(e.placement().heading().read())
                } else {
                    let fx = x(m.forward().x().read()).fchs();
                    fx.fpatan(x(m.forward().y().read()))
                };
                self.rotation().write(a.fsub(x(ped.current_rotation().read())).to_f32());
            }
        }
        if self.entity_dropped().read_raw() != 0 {
            return 1;
        }
        if self.anim_id().read() as u32 != 0xBF || self.anim_blend_hierarchy().is_some() {
            let assoc = self.anim_blend_association().get();
            if assoc.is_null() {
                self.start_anim(ped);
            } else if !x(assoc.blend_delta().read()).fcom(x(g::<f32>(K_ZERO).read())).test_parity(5)
                && self.disallow_dropping_on_anim_end().read_raw() == 0
            {
                hold_drop_entity(self.into(), ped.into(), 1);
            }
        }
        let entity = self.entity_to_hold().get();
        if entity.is_null() {
            return 0;
        }
        match v_task_type(self.into()) {
            0x133 => {
                let grp = self.anim_group_id().read();
                if (grp == 0x51 || grp == 0x52 || grp == 0x53)
                    && ped_is_player(ped.into()) != 0
                    && pad_exit_vehicle_just_down(player_get_pad(ped.into())) != 0
                {
                    let mem = task_new(0x40);
                    let task = if mem.is_null() { GPtr::NULL } else { put_down_entity_ctor(mem) };
                    let mut ev = [0u32; 8];
                    let e: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
                    event_script_command_ctor(e, 3, task, 0);
                    EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(e.into(), 0);
                    event_script_command_dtor(e.cast::<u32>());
                }
            }
            0x134 => {
                let assoc = self.anim_blend_association().get();
                if !assoc.is_null() && x(rd::<f32>(self.ptr(), 0x3C)).fcom(x(assoc.current_time().read())).test_any(0x41) {
                    return 0;
                }
                let zero = x(g::<f32>(K_ZERO).read());
                let ox_ne = x(rd::<f32>(self.ptr(), 0x40)).fcom(zero).test_parity(0x44);
                if !ox_ne && !x(rd::<f32>(self.ptr(), 0x44)).fcom(zero).test_parity(0x44) {
                    return 0;
                }
                let mut p = [0f32; 3];
                let pp: GPtr<u8> = GPtr::from_raw(p.as_mut_ptr()).cast();
                matrix_mul_vec(pp.cast::<u8>(), placeable_get_matrix(entity.into()), self.ptr().byte_add(0x40));
                let pm = ped.matrix().get();
                let pos = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
                p[0] = x(p[0]).fsub_m(rd::<f32>(pos, 0)).to_f32();
                p[1] = x(p[1]).fsub_m(rd::<f32>(pos, 4)).to_f32();
                let pz = x(p[2]).fsub_m(rd::<f32>(pos, 8));
                p[2] = pz.to_f32();
                let ts = g::<f32>(TIME_STEP).read();
                let tenth = g::<f32>(K_TENTH).read();
                let sx = pz
                    .fmul_m(pm.right().z().read())
                    .fadd(x(p[1]).fmul_m(pm.right().y().read()))
                    .fadd(x(p[0]).fmul_m(pm.right().x().read()))
                    .fdiv_m(ts)
                    .fmul_m(tenth)
                    .fadd_m(ped.anim_moving_shift_local().x().read());
                ped.anim_moving_shift_local().x().write(sx.to_f32());
                let sy = x(p[2])
                    .fmul_m(pm.forward().z().read())
                    .fadd(x(p[1]).fmul_m(pm.forward().y().read()))
                    .fadd(x(p[0]).fmul_m(pm.forward().x().read()))
                    .fdiv_m(ts)
                    .fmul_m(tenth)
                    .fadd_m(ped.anim_moving_shift_local().y().read());
                ped.anim_moving_shift_local().y().write(sy.to_f32());
                let mut d = [0f32; 3];
                let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
                let r = vector_sub(dp, entity_pos(self.entity_to_hold().read().into()), pos);
                let nx = x(rd::<f32>(r, 0)).fchs();
                ped.aiming_rotation().write(nx.fpatan(x(rd::<f32>(r, 4))).to_f32());
            }
            0x135 => {
                if secondary(ped.into()).is_null() || v_task_type(secondary(ped.into())) != 0x133 {
                    return 0;
                }
                v_task_make_abortable(secondary(ped.into()), ped.into(), 1, 0);
            }
            _ => {}
        }
        0
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_HOLD_ENTITY_PROCESS_PED];
