//! WRITER-NATIVE (batch `native-26`): `CPedGeometryAnalyser::ComputeClosestSurfacePoint(const CPed&, CEntity&,
//! CVector&)` (0x5F3B70) and `CTaskComplexSmartFleeEntity::CreateNextSubTask` (0x65C680), reached when peds walk
//! round / flee from the player on the native and web builds. Ported from the 1.0 US bytes.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::bbox_corners_uncached;
use crate::bindings::flee_entity_create_sub_task as smart_flee_entity_create_sub_task;
use crate::views::TaskComplexSmartFleeEntity;
use sa_core::view::View;
orig! {
    /// `CPedGeometryAnalyser::ComputeClosestSurfacePoint(const CVector&, const CVector corners[4], CVector&)`
    /// (0x5F2C10, cdecl, AL)
    fn closest_surface_point_rect(pos: GPtr<u8>, corners: GPtr<u8>, out: GPtr<u8>) -> u32 = cdecl 0x5F2C10 => unported;
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

/// `CPedGeometryAnalyser::ComputeClosestSurfacePoint(const CPed& ped, CEntity& entity, CVector& out)` (0x5F3B70,
/// cdecl, AL): the entity's bounding-box corners at the ped's height (`ComputeEntityBoundingBoxCornersUncached(ped
/// z, entity, corners)`), then `ComputeClosestSurfacePoint(ped position, corners, out)`; returns its EAX.
#[hook(addr = 0x5F3B70, conv = cdecl, name = "CPedGeometryAnalyser::ComputeClosestSurfacePoint-ped",
       expect = "8B 4C 24 04 8B 41 14",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn compute_closest_surface_point_ped(ped: GPtr<u8>, e: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let m = rd::<GPtr<u8>>(ped, 0x14);
    let p = if m.is_null() { ped.byte_add(4) } else { m.byte_add(0x30) };
    let mut corners = [0f32; 12];
    let cp: GPtr<u8> = GPtr::from_raw(corners.as_mut_ptr()).cast();
    bbox_corners_uncached(x(rd::<f32>(p, 8)).to_f32(), e, cp);
    closest_surface_point_rect(p, cp, out)
}

#[hook]
impl TaskComplexSmartFleeEntity {
    /// `CTaskComplexSmartFleeEntity::CreateNextSubTask(CPed*)` (0x65C680, `ret 4`). The sub-task's type is read twice
    /// (the first result unused, as in the original). With a flee target (+0xC): after 0xCB `CreateSubTask(0x38E)`;
    /// otherwise (and without a target after 0xCB too) 0xCB / 0x38E finish with `CreateSubTask(0x516)`; anything else
    /// null.
    #[hook(addr = 0x65C680, conv = thiscall, name = "CTaskComplexSmartFleeEntity::CreateNextSubTask",
           expect = "56 8B F1 8B 46 0C",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        let has_target = self.flee_from().is_some();
        task_get_type(self.sub_task().get().ptr());
        let ty = task_get_type(self.sub_task().get().ptr());
        if has_target && ty == 0xCB {
            return smart_flee_entity_create_sub_task(self.ptr(), 0x38E);
        }
        if ty == 0xCB || ty == 0x38E {
            return smart_flee_entity_create_sub_task(self.ptr(), 0x516);
        }
        GPtr::NULL
    }
}

/// `CPedGeometryAnalyser::ComputeClosestSurfacePoint(const CVector& pos, CEntity& entity, CVector& out)` (0x5F36F0,
/// cdecl, AL; FRONTIER-2 part 4, the big car route of the crossing run): the entity's bounding-box corners at `pos.z`,
/// then `ComputeClosestSurfacePoint(pos, corners, out)`; returns its EAX.
#[hook(addr = 0x5F36F0, conv = cdecl, name = "CPedGeometryAnalyser::ComputeClosestSurfacePoint-pos",
       expect = "8B 4C 24 08 83 EC 30",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn compute_closest_surface_point_pos(pos: GPtr<u8>, e: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let mut corners = [0f32; 12];
    let cp: GPtr<u8> = GPtr::from_raw(corners.as_mut_ptr()).cast();
    bbox_corners_uncached(x(rd::<f32>(pos, 8)).to_f32(), e, cp);
    closest_surface_point_rect(pos, cp, out)
}


/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_COMPUTE_CLOSEST_SURFACE_POINT_PED, HOOK_TASK_COMPLEX_SMART_FLEE_ENTITY_CREATE_NEXT_SUB_TASK, HOOK_COMPUTE_CLOSEST_SURFACE_POINT_POS];
