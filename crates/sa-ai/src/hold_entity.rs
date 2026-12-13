//! `CTaskSimpleHoldEntity::SetPedPosition` (batch `mvpj-ai-4`). Ported from the 1.0 US bytes; unverified
//! (docs/verify/HOWTO.md).
//!
//! `CTaskSimpleHoldEntity` (from the bytes): +8 held entity, +0xC offset (CVector), +0x18 u8 bone frame index,
//! +0x19 flags (bit 4: offset in bone space), +0x1C heading, +0x35 u8 "entity required", +0x38 animation
//! association, +0x3C animation time.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::entity_update_rw_frame;
use sa_core::bindings::matrix_assign;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_rotate_z;
use sa_core::bindings::matrix_update_matrix;
use sa_core::bindings::matrix_update_rw_matrix;
use sa_core::bindings::rw_v3d_transform_points;
use sa_world::bindings::hold_entity_drop_entity;
use sa_world::bindings::matrix_copy_ctor;
use sa_world::bindings::multiply3x3 as multiply_3x3;
use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::placeable_set_posn;
use sa_world::bindings::simple_transform_update_rw_matrix;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as hanim_hierarchy_get_matrix_array;
use sa_core::bindings::rp_hanim_id_get_index as hanim_id_get_index;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type_he(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_task_make_abortable_he(t: GPtr<u8>, p: GPtr<u8>, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
}

use sa_core::field::ptr_of as vp;
use crate::views::TaskSimpleHoldEntity;
use sa_core::views::EntityFlags;
use sa_world::views::Ped;
use sa_core::view::View;

impl TaskSimpleHoldEntity {
    /// The matrix of the ped's bone frame `this+0x18` (`RpHAnimHierarchyGetMatrixArray` + index * 0x40).
    fn bone_matrix(self, ped: Ped) -> GPtr<u8> {
        let h = GPtr::<u8>::addr(get_anim_hierarchy_from_skin_clump(GPtr::from_addr(ped.rw_object().bits().read() as usize))) as u32;
        let frame = rd::<GPtr<u8>>(ped.ptr(), 0x488 + isize::from(self.bone_frame_id().read()) * 4);
        let idx = hanim_id_get_index(GPtr::from_addr(h as usize), rd::<u32>(frame, 0x14));
        hanim_hierarchy_get_matrix_array(GPtr::from_addr(h as usize)).byte_add(idx as isize * 0x40)
    }
}

#[hook]
impl TaskSimpleHoldEntity {
    /// `CTaskSimpleHoldEntity::SetPedPosition(CPed*)` (0x6940A0, thiscall, `ret 4`). Pick-up task (type 0x134):
    /// without an association (+0x38), or with the time +0x3C above its current time (+0x20) → AL = 0. Put-down
    /// task (0x135) with +0x35 clear and no association or +0x3C below its time: `DropEntity(ped, false)` when an
    /// entity is held, AL = 0. No held entity → `MakeAbortable(ped, 1, NULL)`, AL = 0. Else the entity's flag
    /// +0x1C bit 7 = the ped's; ped +0x474 bit 10 clear → the entity at the ped's position. Else bone-space offset
    /// (+0x19 bit 4): `RwV3dTransformPoints` of the offset by the bone matrix, the entity matrix
    /// `UpdateMatrix(bone)`, position = that point. Else: R = `Multiply3x3(ped matrix, offset)`, P = the bone
    /// matrix position, R = f32(P + R) per axis; a copy of the ped matrix `RotateZ(+0x1C)` becomes the entity
    /// matrix, position R. Then the entity's RW matrix is updated (`CMatrix::UpdateRwMatrix`, or
    /// `CSimpleTransform::UpdateRwMatrix` without a matrix) when it has an RW object, `UpdateRwFrame`, AL = 1.
    /// EAX's upper bytes are left from the FPU status or earlier calls in the original (not reproduced).
    #[hook(addr = 0x6940a0, conv = thiscall, name = "CTaskSimpleHoldEntity::SetPedPosition", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "grove-walk",
           note = "writes the held entity's matrix and RW frame (heap)")]
    pub fn set_ped_position(self, ped: Ped) -> u8 {
        let ty = v_task_type_he(self.into());
        if ty == 0x134 {
            let a = self.anim_blend_association().get();
            if a.is_null() || !x(rd::<f32>(self.ptr(), 0x3C)).fcom(x(a.current_time().read())).test_any(0x41) {
                return 0;
            }
        } else if v_task_type_he(self.into()) == 0x135 && self.entity_requires_processing().read_raw() == 0 {
            let a = self.anim_blend_association().get();
            if a.is_null() || !x(rd::<f32>(self.ptr(), 0x3C)).fcom(x(a.current_time().read())).test_parity(0x05) {
                if !self.entity_to_hold().get().is_null() {
                    hold_entity_drop_entity(self.into(), ped.into(), 0);
                }
                return 0;
            }
        }
        let e = self.entity_to_hold().get();
        if e.is_null() {
            v_task_make_abortable_he(self.into(), ped.into(), 1, 0);
            return 0;
        }
        let ef = e.flags().read().bits();
        e.flags().write(EntityFlags::from_bits_retain(ef ^ ((ped.flags().read().bits() ^ ef) & 0x80)));
        if ped.ped_flags3().read().bits() & 0x400 == 0 {
            let m = ped.matrix().get();
            let p = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            placeable_set_posn(self.entity_to_hold().read().into(), p.cast::<f32>());
        } else if self.bone_flags().read() & 0x10 != 0 {
            let mut v = [self.position().x().read(), self.position().y().read(), self.position().z().read()];
            let bm = self.bone_matrix(ped);
            rw_v3d_transform_points(GPtr::<u8>::cast::<f32>(vp(&mut v)), GPtr::<u8>::cast::<f32>(vp(&mut v)), 1, bm);
            matrix_update_matrix(placeable_get_matrix(self.entity_to_hold().read().into()), bm);
            placeable_set_posn(self.entity_to_hold().read().into(), GPtr::<u8>::cast::<f32>(vp(&mut v)));
        } else {
            let mut off = [self.position().x().read(), self.position().y().read(), self.position().z().read()];
            let mut tmp = [0f32; 3];
            let r = multiply_3x3(vp(&mut tmp), ped.matrix().read().into(), vp(&mut off));
            let mut rv = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
            let bp = self.bone_matrix(ped).byte_add(0x30);
            let pm = ped.matrix().get();
            for (i, v) in rv.iter_mut().enumerate() {
                *v = x(rd::<f32>(bp, i as isize * 4)).fadd_m(*v).to_f32();
            }
            let mut mat = [0u32; 0x48 / 4];
            let mp: GPtr<u8> = GPtr::from_raw(mat.as_mut_ptr()).cast();
            matrix_copy_ctor(mp, pm.into());
            matrix_rotate_z(mp, self.rotation().read());
            matrix_assign(placeable_get_matrix(self.entity_to_hold().read().into()), mp);
            placeable_set_posn(self.entity_to_hold().read().into(), GPtr::<u8>::cast::<f32>(vp(&mut rv)));
            matrix_dtor(mp);
        }
        let e = self.entity_to_hold().get();
        let rw = e.rw_object().read();
        if !rw.is_null() {
            let frame_m = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
            let m = e.matrix().get();
            if m.is_null() {
                simple_transform_update_rw_matrix(e.ptr().byte_add(4), frame_m);
            } else {
                matrix_update_rw_matrix(m.into(), frame_m);
            }
        }
        entity_update_rw_frame(GPtr::<u8>::from(self.entity_to_hold().read()).into());
        1
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_HOLD_ENTITY_SET_PED_POSITION];
