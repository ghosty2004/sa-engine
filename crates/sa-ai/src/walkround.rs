//! PORT-AI-4 (helper B, round 2): `CTaskComplexWalkRoundCar`, `CTaskComplexWalkRoundObject` and
//! `CTaskComplexWalkRoundBuildingAttempt`. Ported from the 1.0 US bytes (the EXE wins over gta-reversed and
//! the specs). Every call to another catalogued function goes through `orig!` at the original address;
//! task objects keep their original vtables and come from the original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;

use crate::bindings::compute_closest_surface_point_ped;
use crate::bindings::compute_entity_hit_side;
use crate::bindings::is_player_to_quit_car_enter;
use sa_world::bindings::point_route_add as point_route_add_48e180;
use crate::bindings::task_timer_is_out_of_time;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::placeable_allocate_matrix;
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::go_to_point_and_stand_still_ctor;
use crate::bindings::create_route_task as object_create_route_task_orig;
use sa_core::bindings::vector_from_multiply;
use sa_world::bindings::follow_point_route_ctor;
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CPedGeometryAnalyser::ComputeClosestSurfacePoint-pos(const CVector*, CEntity*, CVector*)` (0x5F36F0, cdecl)
    fn compute_closest_surface_point_pos(pos: GPtr<u8>, e: GPtr<u8>, out: GPtr<u8>) = cdecl 0x5F36F0 => unported;
    impl TaskComplexWalkRoundBuildingAttempt {
        /// `CTaskComplexWalkRoundBuildingAttempt::CreateSubTask(eTaskType, CPed*)` (0x654C80, `ret 8`)
        pub fn create_sub_task(self, ty: u32, ped: Ped) -> GPtr<u8> = thiscall 0x654C80 => unported;
    }
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as ent_pos;
use sa_core::views::Vector;
use sa_world::views::VehicleFlags;
use sa_world::views::PedFlags4;

/// The shared body of the two `CreateRouteTask`s: null for an empty route (+0x20), else a
/// `CTaskComplexFollowPointRoute(ms, route, 0, [0x86FC98], 0, true, false, false)`.
fn create_route_task(this: GPtr<u8>, ms: u32) -> GPtr<u8> {
    if rd::<u32>(rd::<GPtr<u8>>(this, 0x20), 0) == 0 {
        return GPtr::NULL;
    }
    let t = task_new(0x3C);
    if t.is_null() {
        return t;
    }
    follow_point_route_ctor(t, ms, rd::<GPtr<u8>>(this, 0x20), 0, g::<u32>(0x86FC98).read(), 0, 1, 0, 0)
}

#[hook]
impl TaskComplexWalkRoundCar {
    /// `CTaskComplexWalkRoundCar::CreateRouteTask(CPed*)` (0x6542E0, `ret 4`): a point-route task over the
    /// route (+0x20) with the move state byte +0xC (sign-extended); null for an empty route.
    #[hook(addr = 0x6542E0, conv = thiscall, name = "CTaskComplexWalkRoundCar::CreateRouteTask", expect = "6A FF 68 DB 35 84 00")]
    pub fn create_route_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        create_route_task(self.into(), i32::from(self.move_state().read() as i8) as u32)
    }
}

#[hook]
impl TaskComplexWalkRoundObject {
    /// `CTaskComplexWalkRoundObject::CreateRouteTask(CPed*)` (0x655140, `ret 4`): as the car version with the
    /// move state dword +0xC.
    #[hook(addr = 0x655140, conv = thiscall, name = "CTaskComplexWalkRoundObject::CreateRouteTask", expect = "6A FF 68 2B 37 84 00")]
    pub fn create_route_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        create_route_task(self.into(), self.move_state().read() as u32)
    }
}

#[hook]
impl TaskComplexWalkRoundCar {
    /// `CTaskComplexWalkRoundCar::ControlSubTask(CPed*)` (0x654370, `ret 4`): a new route (flag 2 of +0xD)
    /// restarts; a player quitting the car entry (`IsPlayerToQuitCarEnter`, start time +0x54, sub-task 0x389)
    /// or a 0x389 sub-task whose timer (+0x24) ran out asks to finish; the sub-task is kept only while the car
    /// (+0x1C) is within `[0x86F140]` (squared, 3D) of the stored position (+0x30) and both stored directions
    /// (+0x3C forward vs matrix +0x10, +0x48 right vs matrix +0) still have a dot product >= `[0x86F144]`, and
    /// nothing asked to finish; otherwise an abortable sub-task (`MakeAbortable(ped, 1, null)`) ends the task
    /// (null), and a quitting player also aborts the primary 0x2BD task (intelligence +0x10). The car's matrix
    /// is read without a null check when the car has none (kept).
    #[hook(addr = 0x654370, conv = thiscall, name = "CTaskComplexWalkRoundCar::ControlSubTask", expect = "56 8B F1 8A 46 0D")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let f = self.flags_d().read().bits();
        if f & 2 != 0 {
            self.flags_d().write(TaskComplexWalkRoundCarFlags::from_bits_retain(f & 0xFD));
            return v_create_first_sub_task(self.into(), ped);
        }
        let sub = || self.sub_task().get();
        let mut finish = false;
        let mut quit = false;
        if ped_is_player(ped.into()) != 0
            && !self.veh().get().is_null()
            && self.enter_car_start_time().read() != -1
            && is_player_to_quit_car_enter(ped.into(), self.veh().read().into(), self.enter_car_start_time().read() as u32, sub().into()) != 0
            && v_get_task_type(sub().into()) == 0x389
        {
            quit = true;
            finish = true;
        } else if v_get_task_type(sub().into()) == 0x389 && task_timer_is_out_of_time(self.ptr().byte_add(0x24)) != 0 {
            finish = true;
        }
        let veh = self.veh().get();
        if !veh.is_null() {
            let m = veh.matrix().get();
            let p = ent_pos(veh.into());
            let a = x(self.veh_pos().x().read()).fsub_m(rd::<f32>(p, 0));
            let b = x(self.veh_pos().y().read()).fsub_m(rd::<f32>(p, 4));
            let c = x(self.veh_pos().z().read()).fsub_m(rd::<f32>(p, 8));
            let d2 = c.fmul(c).fadd(b.fmul(b)).fadd(a.fmul(a));
            if d2.fcom(x(g::<f32>(0x86F140).read())) != Cmp::Greater {
                let k = x(g::<f32>(0x86F144).read());
                let d1 = x(m.forward().z().read())
                    .fmul_m(self.veh_mat_fwd().z().read())
                    .fadd(x(m.forward().y().read()).fmul_m(self.veh_mat_fwd().y().read()))
                    .fadd(x(m.forward().x().read()).fmul_m(self.veh_mat_fwd().x().read()));
                if d1.fcom(k) != Cmp::Less {
                    let d2 = x(self.veh_mat_right().z().read())
                        .fmul_m(m.right().z().read())
                        .fadd(x(self.veh_mat_right().y().read()).fmul_m(m.right().y().read()))
                        .fadd(x(m.right().x().read()).fmul_m(self.veh_mat_right().x().read()));
                    if d2.fcom(k) != Cmp::Less && !finish {
                        return sub().into();
                    }
                }
            }
        }
        if v_make_abortable(sub().into(), ped, 1, GPtr::NULL) == 0 {
            return sub().into();
        }
        if quit {
            let t = PedIntelligence::from(ped.intelligence().read()).task_manager().primary_tasks().at(3).get();
            if !t.is_null() && v_get_task_type(t.into()) == 0x2BD {
                v_make_abortable(t.into(), ped, 0, GPtr::NULL);
            }
        }
        GPtr::NULL
    }
}

#[hook]
impl TaskComplexWalkRoundBuildingAttempt {
    /// `CTaskComplexWalkRoundBuildingAttempt::ComputeMoveDir(CPed*, CVector* out)` (0x654B80, `ret 8`): `out`
    /// = the stored direction (+0x2C) minus its projection on the 2D offset target (+0x14/+0x18) - ped (the
    /// z term multiplies by `[0x858B50]`; `out.z` = 0); normalised, or the ped's matrix right vector (no null
    /// check) when its squared 2D length is below `[0x86F360]`. The original keeps `out.x` in its own ped
    /// argument slot for the length (a local here).
    #[hook(addr = 0x654B80, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::ComputeMoveDir", expect = "8B 54 24 04 8B 42 14")]
    pub fn compute_move_dir(self, ped: Ped, out: GPtr<u8>) {
        let vector = Vector::from(out);
        let p = ent_pos(ped.into());
        let a = x(self.target_pos().x().read()).fsub_m(rd::<f32>(p, 0));
        let b = x(self.target_pos().y().read()).fsub_m(rd::<f32>(p, 4));
        for o in [0, 4, 8] {
            wr::<u32>(out, o, rd::<u32>(self.ptr(), 0x2C + o));
        }
        let t0 = b.fmul_m(self.normal().y().read()).fadd(a.fmul_m(self.normal().x().read()));
        let dz = self.normal().z().read();
        vector.z().write(0.0);
        let t = t0.fadd(x(dz).fmul_m(rdata::ZERO.get()));
        let ex = f32_of(a.fsub(t.fmul_m(vector.x().read())));
        vector.x().write(ex);
        let ey = b.fsub(t.fmul_m(vector.y().read()));
        vector.y().write(f32_of(ey));
        let l2 = ey.fmul(ey).fadd(x(ex).fmul_m(ex));
        if l2.fcom(x(g::<f32>(0x86F360).read())) == Cmp::Less {
            let m = ped.matrix().get();
            for o in [0, 4, 8] {
                wr::<u32>(out, o, rd::<u32>(m.ptr(), o));
            }
            return;
        }
        vector_normalise(out.cast::<[f32;3]>());
    }

    /// `CTaskComplexWalkRoundBuildingAttempt::CreateNextSubTask(CPed*)` (0x656E70, `ret 4`): a pending finish
    /// (flag 0x10 of +0x49) → 0x516 and clears ped +0x478 bit 0x40; by sub-task type: 0x384/0x19B/0x1A5/0x1A6
    /// → 0x386 with flag 2 (the ped passed), else 0x1A6; 0x386 → 0x389; 0xCB → 0x516 (clearing the ped bit);
    /// 0x389 → 0x516; other types clear the ped bit and return null. `CreateSubTask` gets a null ped except
    /// for 0x386.
    #[hook(addr = 0x656E70, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::CreateNextSubTask", expect = "56 8B F1 8A 46 49")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let clear = || ped.ped_flags4().update(|f| f - PedFlags4::IGNORE_HEIGHT_CHECK_ON_GOTO_POINT_TASK);
        if self.flags_49().read().bits() & 0x10 != 0 {
            let t = self.create_sub_task(0x516, Ped::from(GPtr::<u8>::NULL));
            clear();
            return t;
        }
        match v_get_task_type(self.sub_task().read().into()) {
            0x384 | 0x19B | 0x1A5 | 0x1A6 => {
                if self.flags_49().read().bits() & 2 != 0 {
                    self.create_sub_task(0x386, ped)
                } else {
                    self.create_sub_task(0x1A6, Ped::from(GPtr::<u8>::NULL))
                }
            }
            0x386 => self.create_sub_task(0x389, Ped::from(GPtr::<u8>::NULL)),
            0xCB => {
                clear();
                self.create_sub_task(0x516, Ped::from(GPtr::<u8>::NULL))
            }
            0x389 => self.create_sub_task(0x516, Ped::from(GPtr::<u8>::NULL)),
            _ => {
                clear();
                GPtr::NULL
            }
        }
    }
}

#[hook]
impl TaskComplexWalkRoundObject {
    /// `CTaskComplexWalkRoundObject::CreateNextSubTask(CPed*)` (0x657220, `ret 4`): null without an object
    /// (+0x1C); 0x387 → the route task; 0x386 with a route → the route task; 0x386 without one computes the
    /// closest surface point of the object to the ped into a local, and when it lies on the same side as the
    /// target (+0x10, `ComputeEntityHitSide`) adds it and the target's closest surface point to the route
    /// (0x48E180) and returns the route task; on another side goes to that point and stands still (move state
    /// 4, radius `[0x86FC84]`, slow-down `[0x86FC88]`); other types (0xCB, 0x389, ...) null.
    #[hook(addr = 0x657220, conv = thiscall, name = "CTaskComplexWalkRoundObject::CreateNextSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.object().get().is_null() {
            return GPtr::NULL;
        }
        match v_get_task_type(self.sub_task().read().into()) {
            0x387 => object_create_route_task_orig(self.into(), ped.into()),
            0x386 => {
                if rd::<u32>(self.point_route().read(), 0) != 0 {
                    return object_create_route_task_orig(self.into(), ped.into());
                }
                let mut l = [0u32; 3];
                let lp = buf(&mut l);
                compute_closest_surface_point_ped(ped.into(), self.object().read().into(), lp);
                let s1 = compute_entity_hit_side(lp, self.object().read().into()) as i32;
                let target = self.ptr().byte_add(0x10);
                let s2 = compute_entity_hit_side(target, self.object().read().into()) as i32;
                if s1 == s2 {
                    point_route_add_48e180(self.point_route().read(), lp);
                    compute_closest_surface_point_pos(target, self.object().read().into(), lp);
                    point_route_add_48e180(self.point_route().read(), lp);
                    return object_create_route_task_orig(self.into(), ped.into());
                }
                let t = task_new(0x28);
                if t.is_null() {
                    return t;
                }
                go_to_point_and_stand_still_ctor(t, 4, lp.cast::<u32>(), f32::from_bits(g::<u32>(0x86FC84).read()), f32::from_bits(g::<u32>(0x86FC88).read()), 0, 0)
            }
            _ => GPtr::NULL,
        }
    }
}

#[hook]
impl TaskComplexWalkRoundBuildingAttempt {
    /// `CTaskComplexWalkRoundBuildingAttempt::ControlSubTask(CPed*)` (0x658020, `ret 4`): a finished task
    /// (flag 0x10 of +0x49) keeps its sub-task; with flag 4, a vanished entity (+0x38) or one whose transformed
    /// offset (+0x3C, through its matrix, allocated and updated when missing) moved more than `[0x86F150]`
    /// (squared, 3D) from the stored point (+0x14) finishes with a stand-still (0xCB, null ped); without a
    /// route (flag 2) computes it; with a route not yet started (flag 0x20) an abortable sub-task
    /// (`MakeAbortable(ped, 1, null)`) starts it (0x389 when the route at +0xC has points, else finishes with
    /// 0x19B; null ped); finally a 0x389 sub-task above the intelligence limit (`[0x86C938]`) that aborts is
    /// replaced by 0x19B (ped passed) and the task finishes.
    #[hook(addr = 0x658020, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::ControlSubTask", expect = "83 EC 0C 56 8B F1")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let al = self.flags_49().read().bits();
        if al & 0x10 != 0 {
            return self.sub_task().read().into();
        }
        if al & 4 != 0 {
            let e = self.target_entity().get();
            if e.is_null() {
                self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(al | 0x10));
                return self.create_sub_task(0xCB, Ped::from(GPtr::<u8>::NULL));
            }
            if e.matrix().get().is_null() {
                placeable_allocate_matrix(e.into());
                simple_transform_update_matrix(e.ptr().byte_add(4), e.matrix().read().into());
            }
            let mut l = [0u32; 3];
            let lp = buf(&mut l);
            vector_from_multiply(lp, e.matrix().read().into(), self.ptr().byte_add(0x3C));
            let a = x(rd::<f32>(lp, 0)).fsub_m(self.target_pos().x().read());
            let b = x(rd::<f32>(lp, 4)).fsub_m(self.target_pos().y().read());
            let c = x(rd::<f32>(lp, 8)).fsub_m(self.target_pos().z().read());
            let d2 = c.fmul(c).fadd(b.fmul(b)).fadd(a.fmul(a));
            if d2.fcom(x(g::<f32>(0x86F150).read())) == Cmp::Greater {
                self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 0x10));
                return self.create_sub_task(0xCB, Ped::from(GPtr::<u8>::NULL));
            }
        }
        let al = self.flags_49().read().bits();
        if al & 2 == 0 {
            self.compute_route(ped);
        } else if al & 0x20 == 0 && v_make_abortable(self.sub_task().read().into(), ped, 1, GPtr::NULL) != 0 {
            let al = self.flags_49().read().bits() | 0x20;
            self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(al));
            if rd::<u32>(self.route().read(), 0) != 0 {
                return self.create_sub_task(0x389, Ped::from(GPtr::<u8>::NULL));
            }
            self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(al | 0x10));
            return self.create_sub_task(0x19B, Ped::from(GPtr::<u8>::NULL));
        }
        let mut ret = self.sub_task().read().into();
        if v_get_task_type(ret) == 0x389
            && PedIntelligence::from(ped.intelligence().read()).another_static_counter().read() > g::<i32>(0x86C938).read()
            && v_make_abortable(self.sub_task().read().into(), ped, 1, GPtr::NULL) != 0
        {
            self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 0x10));
            ret = self.create_sub_task(0x19B, ped);
        }
        ret
    }
}

use crate::bindings::bbox_planes as compute_entity_bounding_box_planes;
use crate::bindings::compute_entity_bounding_box_corners;
use crate::bindings::compute_entity_hit_side_ped;
use crate::bindings::geometry_compute_route_round_entity_bbox as compute_route_round_entity_bounding_box;

#[hook]
impl TaskComplexWalkRoundCar {
    /// `CTaskComplexWalkRoundCar::ComputeRouteRoundSmallCar(CPed*)` (0x6544F0, thiscall, `ret 4`; float in ST0).
    /// x87. Vehicle V = +0x1C, target T = +0x10. Box corners and planes of V at the ped's z (cached versions); the
    /// side the ped hits (`ComputeEntityHitSide`, -1 none) gives the result distance f32(n.z*p.z + n.y*p.y + n.x*p.x
    /// + d) of the ped position p, else 0. With flag +0xD bit 0: the plane distances of T (plane 0 summed x, z, y;
    /// planes 1..3 y, x, z; each stored f32) up to the first not below 0; T inside all four → the side of T
    /// (`ComputeEntityHitSide(T, V)`), s = 0.05 - that plane's distance (register), T.x = f32(T.x + s*n.x), T.y,
    /// T.z plus the f32 products. Then `ComputeRouteRoundEntityBoundingBox(ped, V, T, route +0x20, the signed low
    /// nibble of +0xE)` and its low 4 bits go to bits 2..5 of +0xD. Returns the distance.
    #[hook(addr = 0x6544f0, conv = thiscall, name = "CTaskComplexWalkRoundCar::ComputeRouteRoundSmallCar",
           expect = "81 EC 84 00 00 00 53", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_route_round_small_car(self, ped: Ped) -> X87 {
        let veh = self.veh().get();
        let pz = rd::<u32>(ent_pos(ped.into()), 8);
        let mut corners = [0u32; 12];
        compute_entity_bounding_box_corners(pz, veh.into(), buf(&mut corners));
        let pz = rd::<u32>(ent_pos(ped.into()), 8);
        let mut normals = [0u32; 12];
        let mut ds = [0u32; 4];
        compute_entity_bounding_box_planes(pz, self.veh().read().into(), buf(&mut normals), buf(&mut ds));
        let side = compute_entity_hit_side_ped(ped.into(), self.veh().read().into());
        let nf = |i: usize| f32::from_bits(normals[i]);
        let dsf = |i: usize| f32::from_bits(ds[i]);
        let mut dist = 0f32;
        if side != -1 {
            let p = ent_pos(ped.into());
            let s = side as usize;
            dist = x(nf(s * 3 + 2))
                .fmul_m(rd::<f32>(p, 8))
                .fadd(x(nf(s * 3 + 1)).fmul_m(rd::<f32>(p, 4)))
                .fadd(x(nf(s * 3)).fmul_m(rd::<f32>(p, 0)))
                .fadd_m(dsf(s))
                .to_f32();
        }
        if self.flags_d().read().bits() & 1 != 0 {
            let t = self.ptr().byte_add(0x10);
            let (tx, ty, tz) = (rd::<f32>(t, 0), rd::<f32>(t, 4), rd::<f32>(t, 8));
            let mut dd = [0f32; 4];
            let mut k = 0;
            while k < 4 {
                let n = |i: usize| nf(k * 3 + i);
                let v = if k == 0 {
                    x(n(0)).fmul_m(tx).fadd(x(n(2)).fmul_m(tz)).fadd(x(ty).fmul_m(n(1)))
                } else {
                    x(n(1)).fmul_m(ty).fadd(x(n(0)).fmul_m(tx)).fadd(x(n(2)).fmul_m(tz))
                }
                .fadd_m(dsf(k));
                dd[k] = v.to_f32();
                if !v.fcom(X87::zero()).c0() {
                    break;
                }
                k += 1;
            }
            if k == 4 {
                let side2 = compute_entity_hit_side(t, self.veh().read().into()) as i32;
                if side2 != -1 {
                    let s2 = side2 as usize;
                    let s = x(dd[s2]).fchs().fadd_m(0.05);
                    let sx = s.fmul_m(nf(s2 * 3));
                    let sy = s.fmul_m(nf(s2 * 3 + 1)).to_f32();
                    let sz = s.fmul_m(nf(s2 * 3 + 2)).to_f32();
                    wr::<f32>(t, 0, sx.fadd_m(rd::<f32>(t, 0)).to_f32());
                    wr::<f32>(t, 4, x(sy).fadd_m(rd::<f32>(t, 4)).to_f32());
                    wr::<f32>(t, 8, x(sz).fadd_m(rd::<f32>(t, 8)).to_f32());
                }
            }
        }
        let nib = i32::from((rd::<u8>(self.ptr(), 0xE) << 4) as i8) >> 4;
        let r = compute_route_round_entity_bounding_box(ped.into(), self.veh().read().into(), self.ptr().byte_add(0x10), self.route().read(), nib);
        let b = self.flags_d().read().bits();
        self.flags_d().write(TaskComplexWalkRoundCarFlags::from_bits_retain(b ^ (((r as u8) << 2 ^ b) & 0x3C)));
        x(dist)
    }
}

use crate::bindings::hit_wall_ctor;
use sa_core::bindings::vector_dot_product;
use sa_world::bindings::ctor_48df30 as scratch_head_ctor;
orig! {
    /// `CTaskComplexWalkRoundObject::CreateSubTask(int32 type, CPed*)` (`FUN_00655290`, `ret 8`)
    fn object_create_sub_task(t: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> = thiscall 0x655290 => unported;
}

#[hook]
impl TaskComplexWalkRoundObject {
    /// `CTaskComplexWalkRoundObject::ControlSubTask(CPed*)` (0x6575F0, thiscall, `ret 4`). x87. Abort (→ when the
    /// sub-task's `MakeAbortable(ped, 1, NULL)` succeeds, `CreateSubTask(0xCB, ped)`, else the sub-task) when: no
    /// object (+0x1C); or the sub-task is of type 0x389 with the timer set (+0x2C: a pending start +0x2D takes
    /// the current time into +0x24) and now ≥ +0x24 + +0x28 (unsigned); or the ped intelligence's +0x274 is above
    /// 30 ([0x86C938]). Else a sub-task of type 0xCB is kept; otherwise (matrix allocated from the simple transform
    /// when missing) the object is kept while |+0x30 - object position|² ≤ 0.0625, the matrix forward (+0x10)·
    /// +0x3C (z, y, x terms) is not below 0.9 and `DotProduct(+0x48, matrix right)` is not below 0.9; else abort.
    #[hook(addr = 0x6575f0, conv = thiscall, name = "CTaskComplexWalkRoundObject::ControlSubTask", expect = "53 8B 5C 24 08 56 8B F1",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get();
        let abort = |ped: Ped| {
            if v_make_abortable(sub().into(), ped, 1, GPtr::NULL) != 0 {
                object_create_sub_task(self.into(), 0xCB, ped)
            } else {
                sub().into()
            }
        };
        if !self.object().is_some() {
            return abort(ped);
        }
        if v_get_task_type(sub().into()) == 0x389 && (self.field_2_c().read() as u8) != 0 {
            if (self.field_2_d().read() as u8) != 0 {
                self.field_24().write((g::<u32>(0xB7CB84).read()) as i32);
                self.field_2_d().write(0);
            }
            let end = (self.field_28().read() as u32).wrapping_add(self.field_24().read() as u32);
            if g::<u32>(0xB7CB84).read() >= end {
                return abort(ped);
            }
        }
        if PedIntelligence::from(ped.intelligence().read()).another_static_counter().read() > g::<i32>(0x86C938).read() {
            return abort(ped);
        }
        if v_get_task_type(sub().into()) == 0xCB {
            return sub().into();
        }
        let obj = self.object().get();
        if rd::<u32>(obj.ptr(), 0x14) == 0 {
            placeable_allocate_matrix(obj.into());
            simple_transform_update_matrix(obj.ptr().byte_add(4), obj.matrix().read().into());
        }
        let o = self.object().get();
        let m = obj.matrix().get();
        let p = ent_pos(o.into());
        let dx = x(rd::<f32>(self.ptr(), 0x30)).fsub_m(rd::<f32>(p, 0));
        let dy = x(rd::<f32>(self.ptr(), 0x34)).fsub_m(rd::<f32>(p, 4));
        let dz = x(rd::<f32>(self.ptr(), 0x38)).fsub_m(rd::<f32>(p, 8));
        let dsq = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        if !dsq.fcom(x(g::<f32>(0x86F15C).read())).test_any(0x41) {
            return abort(ped);
        }
        let k = x(g::<f32>(0x86F160).read());
        let fwd = x(m.forward().z().read())
            .fmul_m(rd::<f32>(self.ptr(), 0x44))
            .fadd(x(m.forward().y().read()).fmul_m(rd::<f32>(self.ptr(), 0x40)))
            .fadd(x(rd::<f32>(self.ptr(), 0x3C)).fmul_m(m.forward().x().read()));
        if !fwd.fcom(k).test_parity(0x05) {
            return abort(ped);
        }
        let r = X87::from_f64_exact(vector_dot_product(self.ptr().byte_add(0x48), m.into()).to_f64());
        if r.fcom(k).test_parity(0x05) {
            return sub().into();
        }
        abort(ped)
    }
}

#[hook]
impl TaskComplexWalkRoundBuildingAttempt {
    /// `CTaskComplexWalkRoundBuildingAttempt::CreateFirstSubTask(CPed*)` (0x654A00, thiscall, `ret 4`). With flag
    /// +0x49 bit 2: no entity (+0x38) → ped +0x478 bit 6 cleared, NULL; else (matrix allocated when missing) +0x14 =
    /// entity matrix × +0x3C (`CVector::FromMultiply`). Ped +0x478 bit 6 set; by the i8 at +0x48: 1..4 → a new
    /// `CTaskSimpleScratchHead`, 6/7 → a new `CTaskSimpleHitWall` (NULL when the pool is full, the flag stays set);
    /// others → the flag cleared again, NULL.
    #[hook(addr = 0x654a00, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::CreateFirstSubTask",
           expect = "64 A1 00 00 00 00 6A FF", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.flags_49().read().bits() & 4 != 0 {
            let e = self.target_entity().get();
            if e.is_null() {
                ped.ped_flags4().update(|f| f - PedFlags4::IGNORE_HEIGHT_CHECK_ON_GOTO_POINT_TASK);
                return GPtr::NULL;
            }
            if rd::<u32>(e.ptr(), 0x14) == 0 {
                placeable_allocate_matrix(e.into());
                simple_transform_update_matrix(e.ptr().byte_add(4), e.matrix().read().into());
            }
            vector_from_multiply(self.ptr().byte_add(0x14), e.matrix().read().into(), self.ptr().byte_add(0x3C));
        }
        let f = ped.ped_flags4().read().bits() | 0x40;
        ped.ped_flags4().write(PedFlags4::from_bits_retain(f));
        match self.move_state().read() {
            1..=4 => {
                let t = task_new(0x20);
                if t.is_null() { GPtr::NULL } else { scratch_head_ctor(t) }
            }
            6 | 7 => {
                let t = task_new(0x20);
                if t.is_null() { GPtr::NULL } else { hit_wall_ctor(t) }
            }
            _ => {
                ped.ped_flags4().write(PedFlags4::from_bits_retain(f & 0xFFFF_FFBF));
                GPtr::NULL
            }
        }
    }
}

use crate::bindings::stand_still_dtor;
use crate::bindings::stand_still_process_ped;
use sa_core::bindings::vector_normalise_and_mag;
use sa_world::bindings::achieve_heading_ctor;
use sa_world::bindings::tm_find_task_by_type;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_world::bindings::stand_still_ctor;

#[hook]
impl TaskComplexWalkRoundCar {
    /// `CTaskComplexWalkRoundCar::CreateFirstSubTask(CPed*)` (0x658200, thiscall, `ret 4`). x87. Route (+0x20) count =
    /// 0; dist = f32 `ComputeRouteRoundBigCar` (vehicle +0x429 bit 2) or `ComputeRouteRoundSmallCar`; an empty route →
    /// NULL. Timer: +0x24 = now, +0x28 = 20000 (move state +0xC == 4) or 15000, scaled `_ftol(t * [0x858B90])` when the
    /// vehicle has a driver (+0x4C8) or passenger (+0x4C4) slot set; +0x2C = 1; +0x30 = vehicle position, +0x3C its
    /// matrix forward, +0x48 its matrix right. u = f32(route[0] - ped) (z, y, x registers), m = f32 `NormaliseAndMag`;
    /// dot = f32(u·ped forward) (z, y, x). Threshold 2 (move state 4), 4 (6) or 6. A player with a type-0x2BD task in
    /// slot 3 copies its +0x4C to +0x54. Not a big car, m, dist above the threshold and dot above [0x86F424] →
    /// `CreateRouteTask(ped)`. Else a stack `CTaskSimpleStandStill(0, false, false, 8.0)` `ProcessPed`s the ped and a
    /// new `CTaskSimpleAchieveHeading(f32 LimitRadianAngle(GetRadianAngleBetweenPoints(f32(route.x - ped.x),
    /// f32(route.y - ped.y), 0, 0)), 1.0, 0.1)` (NULL when the pool is full) is returned.
    ///
    /// The original keeps the timer, the threshold and the heading in its own `ped` argument slot (popped by `ret 4`).
    #[hook(addr = 0x658200, conv = thiscall, name = "CTaskComplexWalkRoundCar::CreateFirstSubTask", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "stack-residue", recs = "grove-walk")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let route = self.route().read();
        wr::<u32>(route, 0, 0);
        let big = self.veh().get().vehicle_flags().byte_intersects(VehicleFlags::IS_BIG);
        let dist = if big {
            self.compute_route_round_big_car(ped)
        } else {
            self.compute_route_round_small_car(ped)
        }
        .to_f32();
        if rd::<u32>(self.route().read(), 0) == 0 {
            return GPtr::NULL;
        }
        let t: i32 = if self.move_state().read() == 4 { 0x4E20 } else { 0x3A98 };
        let veh = self.veh().get();
        let dur = if rd::<u32>(veh.ptr(), 0x4C8) != 0 || rd::<u32>(veh.ptr(), 0x4C4) != 0 {
            X87::from_i32(t).fmul_m(rdata::FOUR.get()).ftol() as u32 as i32
        } else {
            t
        };
        self.timer().start_time().write(g::<u32>(0xB7CB84).read());
        self.timer().interval().write(dur);
        self.timer().started().write_raw(1);
        let vp = ent_pos(veh.into());
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x30 + i * 4, rd::<u32>(vp, i * 4));
        }
        let m = veh.matrix().get();
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x3C + i * 4, rd::<u32>(m.ptr(), 0x10 + i * 4));
        }
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x48 + i * 4, rd::<u32>(m.ptr(), i * 4));
        }
        let pp = ent_pos(ped.into());
        let r = self.route().read().byte_add(4);
        let dz = x(rd::<f32>(r, 8)).fsub_m(rd::<f32>(pp, 8));
        let dy = x(rd::<f32>(r, 4)).fsub_m(rd::<f32>(pp, 4));
        let dx = x(rd::<f32>(r, 0)).fsub_m(rd::<f32>(pp, 0));
        let mut u = [dx.to_f32(), dy.to_f32(), dz.to_f32()];
        let mag = X87::from_f64_exact(vector_normalise_and_mag(GPtr::from_raw(u.as_mut_ptr()).cast()).to_f64()).to_f32();
        let pm = ped.matrix().get();
        let dot = x(u[2])
            .fmul_m(pm.forward().z().read())
            .fadd(x(u[1]).fmul_m(pm.forward().y().read()))
            .fadd(x(u[0]).fmul_m(pm.forward().x().read()))
            .to_f32();
        let thr: f32 = match self.move_state().read() {
            4 => 2.0,
            6 => 4.0,
            _ => 6.0,
        };
        if ped_is_player(ped.into()) != 0 {
            let tm = ped.intelligence().read().byte_add(4);
            let tk = tm_find_task_by_type(tm, 3, 0x2BD);
            if !tk.is_null() {
                self.enter_car_start_time().write((rd::<u32>(tk, 0x4C)) as i32);
            }
        }
        let gt = |a: f32, b: f32| !x(a).fcom(x(b)).test_any(0x41);
        if !self.veh().get().vehicle_flags().byte_intersects(VehicleFlags::IS_BIG)
            && gt(mag, thr)
            && gt(dist, thr)
            && gt(dot, g::<f32>(0x86F424).read())
        {
            return self.create_route_task_port(ped.into());
        }
        let mut ss = [0u32; 8];
        let sp = buf(&mut ss);
        stand_still_ctor(sp, 0, 0, 0, f32::from_bits(8f32.to_bits()));
        stand_still_process_ped(sp, ped.into());
        let pp = ent_pos(ped.into());
        let r = self.route().read().byte_add(4);
        let hx = x(rd::<f32>(r, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32();
        let hy = x(rd::<f32>(r, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32();
        let a = X87::from_f64_exact(general_get_radian_angle_between_points(hx, hy, 0.0, 0.0).to_f64()).to_f32();
        let h = X87::from_f64_exact(general_limit_radian_angle(a)).to_f32();
        let tk = task_new(0x18);
        let res = if tk.is_null() {
            GPtr::NULL
        } else {
            achieve_heading_ctor(tk, f32::from_bits(h.to_bits()), 0x3F80_0000, 0x3DCC_CCCD)
        };
        stand_still_dtor(sp);
        res
    }
}

orig! {
    /// `CTaskComplexWalkRoundObject::ComputeRoute(CPed*)` (0x6551D0, `ret 4`, ST0; not in the catalogue's names)
    fn object_compute_route(t: GPtr<u8>, ped: Ped) -> f64 = thiscall 0x6551D0 => unported;
}

#[hook]
impl TaskComplexWalkRoundObject {
    /// `CTaskComplexWalkRoundObject::CreateFirstSubTask(CPed*)` (0x657380, thiscall, `ret 4`). x87. No object (+0x1C)
    /// → NULL. Route (+0x20) count = 0; dist = f32 of `FUN_006551D0` (the route computation); an empty route → NULL.
    /// Timer +0x24 = now, +0x28 = 8000 (move state dword +0xC == 4) or 4000, +0x2C = 1; +0x30 = object position, +0x3C
    /// its matrix forward, +0x48 its matrix right (matrix allocated from the simple transform when missing, twice). u =
    /// f32(route[0] - ped) (z, y, x registers), m = f32 `NormaliseAndMag`, dot = u·ped forward (z, y, x; register).
    /// Threshold 2 / 4 / 6 (move state 4 / 6 / other). m, dist above it and dot above [0x86F420] → `CreateRouteTask`;
    /// else a new `CTaskSimpleAchieveHeading(f32 LimitRadianAngle(GetRadianAngleBetweenPoints(f32(route.x - ped.x),
    /// f32(route.y - ped.y), 0, 0)), 1.0, 0.2)` (NULL when the pool is full).
    ///
    /// The original keeps m and the heading in its own `ped` argument slot (popped by `ret 4`).
    #[hook(addr = 0x657380, conv = thiscall, name = "CTaskComplexWalkRoundObject::CreateFirstSubTask", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "stack-residue", recs = "grove-walk")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if !self.object().is_some() {
            return GPtr::NULL;
        }
        wr::<u32>(self.point_route().read(), 0, 0);
        let dist = X87::from_f64_exact(object_compute_route(self.into(), ped)).to_f32();
        if rd::<u32>(self.point_route().read(), 0) == 0 {
            return GPtr::NULL;
        }
        let t: u32 = if (self.move_state().read() as u32) == 4 { 0x1F40 } else { 0xFA0 };
        self.field_24().write((g::<u32>(0xB7CB84).read()) as i32);
        self.field_28().write(t as i32);
        self.field_2_c().write(1);
        let ensure = |o: GPtr<u8>| {
            if rd::<u32>(o, 0x14) == 0 {
                placeable_allocate_matrix(o.into());
                simple_transform_update_matrix(o.byte_add(4), rd::<GPtr<u8>>(o, 0x14));
            }
        };
        let o = self.object().get();
        let op = ent_pos(o.into());
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x30 + i * 4, rd::<u32>(op, i * 4));
        }
        ensure(o.into());
        let m = o.matrix().get();
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x3C + i * 4, rd::<u32>(m.ptr(), 0x10 + i * 4));
        }
        let o = self.object().get();
        ensure(o.into());
        let m = o.matrix().get();
        for i in 0..3isize {
            wr::<u32>(self.ptr(), 0x48 + i * 4, rd::<u32>(m.ptr(), i * 4));
        }
        let pp = ent_pos(ped.into());
        let r = self.point_route().read().byte_add(4);
        let dz = x(rd::<f32>(r, 8)).fsub_m(rd::<f32>(pp, 8));
        let dy = x(rd::<f32>(r, 4)).fsub_m(rd::<f32>(pp, 4));
        let dx = x(rd::<f32>(r, 0)).fsub_m(rd::<f32>(pp, 0));
        let mut u = [dx.to_f32(), dy.to_f32(), dz.to_f32()];
        let mag = X87::from_f64_exact(vector_normalise_and_mag(GPtr::from_raw(u.as_mut_ptr()).cast()).to_f64()).to_f32();
        let pm = ped.matrix().get();
        let dot = x(u[2])
            .fmul_m(pm.forward().z().read())
            .fadd(x(u[1]).fmul_m(pm.forward().y().read()))
            .fadd(x(u[0]).fmul_m(pm.forward().x().read()));
        let thr = x(match self.move_state().read() as u32 {
            4 => rdata::TWO.get(),
            6 => rdata::FOUR.get(),
            _ => rdata::SIX.get(),
        });
        if !x(mag).fcom(thr).test_any(0x41)
            && !x(dist).fcom(thr).test_any(0x41)
            && !dot.fcom(x(g::<f32>(0x86F420).read())).test_any(0x41)
        {
            return object_create_route_task_orig(self.into(), ped.into());
        }
        let pp = ent_pos(ped.into());
        let r = self.point_route().read().byte_add(4);
        let hx = x(rd::<f32>(r, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32();
        let hy = x(rd::<f32>(r, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32();
        let a = X87::from_f64_exact(general_get_radian_angle_between_points(hx, hy, 0.0, 0.0).to_f64()).to_f32();
        let h = X87::from_f64_exact(general_limit_radian_angle(a)).to_f32();
        let tk = task_new(0x18);
        if tk.is_null() {
            return GPtr::NULL;
        }
        achieve_heading_ctor(tk, f32::from_bits(h.to_bits()), 0x3F80_0000, 0x3E4C_CCCD)
    }
}

use sa_core::bindings::cross_product as vector_cross_product;
use sa_world::bindings::process_line_of_sight as world_process_line_of_sight;

use sa_world::world::common::entity_pos as entity_pos_ptr;

/// 1/32767 (0x858C7C): the `rand()` scale
const K_RAND_SCALE: usize = 0x858C7C;
/// 1.0 (0x858624)
const K_ONE_F: usize = 0x858624;
/// 0.5 (0x858B8C): the line start below the ped
const K_HALF_F: usize = 0x858B8C;
/// 0.35 (0x858F9C): the minimum free distance and the step back from the hit
const K_CRAP_ROUTE_MARGIN: usize = 0x858F9C;

#[hook]
impl TaskComplexWalkRoundBuildingAttempt {
    /// `CTaskComplexWalkRoundBuildingAttempt::ComputeCrapRoute(const CPed&)` (0x656F80, thiscall, `ret 4`). x87; two direct
    /// `rand()` calls (return addresses 0x656F8E, 0x65701C).
    ///
    /// `f = rand() * (1/32767) + 1`; `P = (f32(f * N.x), f32(f * N.y), f32(f * N.z))` with N = this +0x2C;
    /// `C = CrossProduct(N, (0, 0, 1))`; `h = 2 * rand() * (1/32767) - 1`; `Q = (f32(P.x + C.x*h), f32(P.y + f32(C.y*h)),
    /// P.z + f32(C.z*h))` (the z as a register value). `start = (ped x, ped y, f32(ped z - 0.5))`, `end = (f32(start.x +
    /// Q.x), f32(Q.y + ped y), f32(Q.z + (ped z - 0.5)))`; `ProcessLineOfSight(start, end, cp, ent, buildings only)`.
    /// No hit → `end` is the point. A hit: `d = f32(hit - start)` per component, `NormaliseAndMag(d)` below 0.35 (or
    /// NaN) → return without the flag; else the point is `(f32(hit.x - d.x*0.35), f32(hit.y - d.y*0.35), f32(hit.z -
    /// f32(d.z*0.35)))`. The point route (+0x10: count +0, 12-byte points +4) takes it when below 8 points; then flag
    /// +0x49 |= 8.
    #[hook(addr = 0x656f80, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::ComputeCrapRoute",
           expect = "81 EC 88 00 00 00", route = "L2", hazards = "none", recs = "grove-walk",
           note = "rand() through at_site (0x656F8E, 0x65701C)")]
    pub fn compute_crap_route(self, ped: Ped) {
        let k_rand = g::<f32>(K_RAND_SCALE).read();
        let k_one = g::<f32>(K_ONE_F).read();
        let r1 = sa_core::orig::at_site(0x656F8E, rand);
        let f = X87::from_i32(r1).fmul_m(k_rand).fadd_m(k_one);
        let n = self.ptr().byte_add(0x2C);
        let mut up = [0f32, 0.0, 1.0];
        let px = f.fmul_m(rd::<f32>(n, 0)).to_f32();
        let py = f.fmul_m(rd::<f32>(n, 4)).to_f32();
        let pz = f.fmul_m(rd::<f32>(n, 8)).to_f32();
        let mut cross = [0f32; 3];
        let out = vector_cross_product(GPtr::from_raw(cross.as_mut_ptr()).cast(), n, GPtr::from_raw(up.as_mut_ptr()).cast());
        let c = [rd::<f32>(out, 0), rd::<f32>(out, 4), rd::<f32>(out, 8)];
        let r2 = sa_core::orig::at_site(0x65701C, rand);
        let h = X87::from_i32(r2).fmul_m(k_rand).fdouble().fsub_m(k_one);
        let cxh = x(c[0]).fmul(h);
        let cyh = x(c[1]).fmul(h).to_f32();
        let czh = x(c[2]).fmul(h).to_f32();
        let qx = x(px).fadd(cxh).to_f32();
        let qy = x(py).fadd_m(cyh).to_f32();
        let qz = x(pz).fadd_m(czh);
        let pos = entity_pos_ptr(ped.into());
        let pz5 = x(rd::<f32>(pos, 8)).fsub_m(g::<f32>(K_HALF_F).read());
        let sy = rd::<f32>(pos, 4);
        let mut start = [rd::<f32>(pos, 0), sy, pz5.to_f32()];
        let mut end = [x(start[0]).fadd_m(qx).to_f32(), x(qy).fadd(x(sy)).to_f32(), qz.fadd(pz5).to_f32()];
        let mut cp = [0u32; 11];
        let mut ent: u32 = 0;
        let hit = world_process_line_of_sight(
            GPtr::from_raw(start.as_mut_ptr()).cast(),
            GPtr::from_raw(end.as_mut_ptr()).cast(),
            GPtr::from_raw(cp.as_mut_ptr()).cast(),
            GPtr::from_raw(&raw mut ent).cast(),
            1, 0, 0, 0, 0, 0, 0, 0,
        );
        let point = if hit == 0 {
            end
        } else {
            let hp = [f32::from_bits(cp[0]), f32::from_bits(cp[1]), f32::from_bits(cp[2])];
            let mut d = [
                x(hp[0]).fsub_m(start[0]).to_f32(),
                x(hp[1]).fsub_m(start[1]).to_f32(),
                x(hp[2]).fsub_m(start[2]).to_f32(),
            ];
            let k = g::<f32>(K_CRAP_ROUTE_MARGIN).read();
            let mag = vector_normalise_and_mag(GPtr::from_raw(d.as_mut_ptr()).cast()).to_f64();
            if X87::from_f64_exact(mag).fcom(x(k)).c0() {
                return;
            }
            let a = x(d[0]).fmul_m(k);
            let b = x(d[1]).fmul_m(k);
            let cz = x(d[2]).fmul_m(k).to_f32();
            [x(hp[0]).fsub(a).to_f32(), x(hp[1]).fsub(b).to_f32(), x(hp[2]).fsub_m(cz).to_f32()]
        };
        let route = self.crap_route().read();
        let count = rd::<i32>(route, 0);
        if count < 8 {
            let slot = route.byte_add(4 + count as isize * 12);
            for (i, v) in point.iter().enumerate() {
                wr::<f32>(slot, 4 * i as isize, *v);
            }
            wr::<i32>(route, 0, count + 1);
        }
        self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 8));
    }
}

use crate::bindings::point_route_assign;
use crate::door_route_fight_strafe::route_add;
use sa_core::field::rd3u as vec3;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use crate::views::{PedIntelligence, TaskComplexWalkRoundBuildingAttempt, TaskComplexWalkRoundBuildingAttemptFlags, TaskComplexWalkRoundCar, TaskComplexWalkRoundCarFlags, TaskComplexWalkRoundObject};
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata;

/// 0.4 (0x858EE8) and 0.2 (0x858CC4): the random spread of the step around the building
const K_ROUTE_SPREAD: usize = 0x858EE8;
const K_ROUTE_SPREAD_HALF: usize = 0x858CC4;
/// 0.7 (0x858CB0): the probe length along the normalised offset
const K_ROUTE_PROBE: usize = 0x858CB0;

/// Appends `p` (three dwords) to a point route (count +0, 12-byte points +4) when it holds fewer than 8.
fn route_push(route: GPtr<u8>, p: &[f32; 3]) {
    let n = rd::<i32>(route, 0);
    if n < 8 {
        let slot = route.byte_add(4 + n as isize * 12);
        for (i, v) in p.iter().enumerate() {
            wr::<f32>(slot, 4 * i as isize, *v);
        }
        wr::<i32>(route, 0, n + 1);
    }
}

#[hook]
impl TaskComplexWalkRoundBuildingAttempt {
    /// `CTaskComplexWalkRoundBuildingAttempt::ComputeRoute(const CPed&)` (0x657BA0, thiscall, `ret 4`). x87; one direct
    /// `rand()` per attempt (return address 0x657C47).
    ///
    /// Route A (+0xC) is emptied; the attempt counter (+0x4A, i8) + 1 reaching 20 → unless flag +0x49 bit 3,
    /// `ComputeCrapRoute(ped)`; route A = route B (+0x10); flag bit 1; done. Else, `N2 = f32(2 * normal +0x2C)`; for i = 1
    /// and, with flag bit 0, -1 (i decreases by 2, else 3, while not below -1):
    /// `ComputeMoveDir(ped, &d)`; `f = rand() * (1/32767) * 0.4 - 0.2 + attempts`; `a = f32(i * (d.x * f) + normal.x *
    /// 0.35)`, `b = f32(f32(d.y * f) * i + f32(normal.y * 0.35))`, `c = f32(f32(normal.z * 0.35) + f32(f32(d.z * f) * i))`;
    /// `o = Normalise((a, b, c)) * 0.7` (f32 per component); `P = (f32(a + +0x20), f32(b + +0x24), f32(c + +0x28 - 0.5))`,
    /// `Q = P - o`, the ped's `V = (x, y, f32(z - 0.5))`. Buildings-only lines of sight: V→P blocked → blocked count + 1;
    /// P→target (+0x14) clear → route A += P, flag bit 1, done. Else `R = P - N2`, `W = Q - N2`; P→R and Q→W clear →
    /// (flag bit 3 clear: route B = (P, R), flag bit 3) and R→target clear → route A += P, R and flag bit 1 (the loop
    /// goes on). After the loop: first attempt and every probe blocked at V→P → attempts = 20.
    #[hook(addr = 0x657ba0, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::ComputeRoute",
           expect = "81 EC 88 00 00 00", route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "rand() through at_site (0x657C47); writes the task's point routes (task pool)")]
    pub fn compute_route(self, ped: Ped) {
        let expected_blocked: i32 = if self.flags_49().read().bits() & 1 != 0 { 2 } else { 1 };
        wr::<u32>(self.route().read(), 0, 0);
        let mut blocked = 0;
        let attempts = self.attempts().read().wrapping_add(1);
        self.attempts().write(attempts);
        if attempts >= 0x14 {
            if self.flags_49().read().bits() & 8 == 0 {
                self.compute_crap_route(ped);
            }
            point_route_assign(self.route().read(), self.crap_route().read());
            self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 2));
            return;
        }
        let n2 = [
            x(self.normal().x().read()).fdouble().to_f32(),
            x(self.normal().y().read()).fdouble().to_f32(),
            x(self.normal().z().read()).fdouble().to_f32(),
        ];
        let k_rand = g::<f32>(K_RAND_SCALE).read();
        let k_margin = g::<f32>(K_CRAP_ROUTE_MARGIN).read();
        let k_probe = g::<f32>(K_ROUTE_PROBE).read();
        let half = g::<f32>(K_HALF_F).read();
        let target = self.ptr().byte_add(0x14);
        let mut i: i32 = 1;
        loop {
            let mut d = [0f32; 3];
            self.compute_move_dir(ped, GPtr::from_raw(d.as_mut_ptr()).cast());
            let r = sa_core::orig::at_site(0x657C47, rand);
            let f = X87::from_i32(r)
                .fmul_m(k_rand)
                .fmul_m(g::<f32>(K_ROUTE_SPREAD).read())
                .fsub_m(g::<f32>(K_ROUTE_SPREAD_HALF).read())
                .fadd(X87::from_i32(i32::from(self.attempts().read())));
            let dxf = x(d[0]).fmul(f);
            let dyf = x(d[1]).fmul(f).to_f32();
            let dzf = x(d[2]).fmul(f).to_f32();
            let fi = i as f32;
            let ax = X87::from_i32(i).fmul(dxf);
            let by = x(dyf).fmul_m(fi);
            let cz = x(dzf).fmul_m(fi).to_f32();
            let ny = x(self.normal().y().read()).fmul_m(k_margin).to_f32();
            let nz = x(self.normal().z().read()).fmul_m(k_margin).to_f32();
            let a = x(self.normal().x().read()).fmul_m(k_margin).fadd(ax).to_f32();
            let b = x(ny).fadd(by).to_f32();
            let c = x(nz).fadd_m(cz).to_f32();
            let mut o = [a, b, c];
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(o.as_mut_ptr()).cast()));
            for v in o.iter_mut() {
                *v = x(*v).fmul_m(k_probe).to_f32();
            }
            i -= if self.flags_49().read().bits() & 1 != 0 { 2 } else { 3 };
            let mut p = [
                x(a).fadd_m(self.pos().x().read()).to_f32(),
                x(b).fadd_m(self.pos().y().read()).to_f32(),
                x(c).fadd_m(self.pos().z().read()).fsub_m(half).to_f32(),
            ];
            let mut q = [x(p[0]).fsub_m(o[0]).to_f32(), x(p[1]).fsub_m(o[1]).to_f32(), x(p[2]).fsub_m(o[2]).to_f32()];
            let pp = entity_pos_ptr(ped.into());
            let mut v = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), x(rd::<f32>(pp, 8)).fsub_m(half).to_f32()];
            let pv = |a: &mut [f32; 3]| -> GPtr<u8> { GPtr::from_raw(a.as_mut_ptr()).cast() };
            if world_get_is_line_of_sight_clear(pv(&mut v), pv(&mut p), 1, 0, 0, 0, 0, 0, 0) == 0 {
                blocked += 1;
            } else if world_get_is_line_of_sight_clear(pv(&mut p), target, 1, 0, 0, 0, 0, 0, 0) != 0 {
                route_push(self.route().read(), &p);
                self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 2));
                return;
            } else {
                let mut rr = [x(p[0]).fsub_m(n2[0]).to_f32(), x(p[1]).fsub_m(n2[1]).to_f32(), x(p[2]).fsub_m(n2[2]).to_f32()];
                let mut w = [x(q[0]).fsub_m(n2[0]).to_f32(), x(q[1]).fsub_m(n2[1]).to_f32(), x(q[2]).fsub_m(n2[2]).to_f32()];
                if world_get_is_line_of_sight_clear(pv(&mut p), pv(&mut rr), 1, 0, 0, 0, 0, 0, 0) != 0
                    && world_get_is_line_of_sight_clear(pv(&mut q), pv(&mut w), 1, 0, 0, 0, 0, 0, 0) != 0
                {
                    if self.flags_49().read().bits() & 8 == 0 {
                        let rb = self.crap_route().read();
                        wr::<u32>(rb, 0, 0);
                        route_push(self.crap_route().read(), &p);
                        route_push(self.crap_route().read(), &rr);
                        self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 8));
                    }
                    if world_get_is_line_of_sight_clear(pv(&mut rr), target, 1, 0, 0, 0, 0, 0, 0) != 0 {
                        route_push(self.route().read(), &p);
                        route_push(self.route().read(), &rr);
                        self.flags_49().write(TaskComplexWalkRoundBuildingAttemptFlags::from_bits_retain(self.flags_49().read().bits() | 2));
                    }
                }
            }
            if i < -1 {
                break;
            }
        }
        if self.attempts().read() == 1 && blocked == expected_blocked {
            self.attempts().write(0x14);
        }
    }
}

/// Writes the three words of a vector.
fn set_vec3(p: GPtr<u8>, v: [u32; 3]) {
    for (i, w) in v.iter().enumerate() {
        wr::<u32>(p, 4 * i as isize, *w);
    }
}

/// `ComputeClosestSurfacePoint(pos, vehicle, out)` (0x5F36F0) with the nominal radius [0x8D22B0] set to 0.7 for the call.
fn closest_from_pos(pos: GPtr<u8>, veh: GPtr<u8>) -> [u32; 3] {
    let saved = g::<u32>(0x8D_22B0).read();
    g::<u32>(0x8D_22B0).write(0x3F33_3333);
    let mut out = [0u32; 3];
    compute_closest_surface_point_pos(pos, veh, GPtr::from_raw(out.as_mut_ptr()).cast());
    g::<u32>(0x8D_22B0).write(saved);
    out
}

#[hook]
impl TaskComplexWalkRoundCar {
    /// `CTaskComplexWalkRoundCar::ComputeRouteRoundBigCar(CPed*)` (0x656BB0, thiscall, `ret 4`, ST0 = 0; FRONTIER-2 part 4,
    /// crossing 4000). Unreversed in gta-reversed; from the bytes. Vehicle +0x1C, target +0x10, route +0x20. With the
    /// nominal radius [0x8D22B0] at 0.7 around each pair of calls: when the ped (0x5F3BC0) and the target (0x5F3AC0) are on
    /// the same side of the vehicle, the route gets the closest surface points to the ped (0x5F3B70) and to the target
    /// (0x5F36F0). Otherwise, with `c` / `d` those points: the ped is moved to `c` and the target to `d` (words), the small
    /// car route computed (its result dropped), both restored; the route becomes `c` followed by the small car route, and
    /// the closest surface point to the target (recomputed) is appended. Each append only while the route has room (8).
    #[hook(addr = 0x656BB0, conv = thiscall, name = "CTaskComplexWalkRoundCar::ComputeRouteRoundBigCar", expect = "81 EC 9C 00 00 00 53",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn compute_route_round_big_car(self, ped: Ped) -> X87 {
        let veh = self.veh().get();
        let target = self.ptr().byte_add(0x10);
        let s1 = compute_entity_hit_side_ped(ped.into(), veh.into());
        let s2 = compute_entity_hit_side(target, self.veh().read().into()) as i32;
        let last = if s1 == s2 {
            let saved = g::<u32>(0x8D_22B0).read();
            g::<u32>(0x8D_22B0).write(0x3F33_3333);
            let mut a = [0u32; 3];
            let mut b = [0u32; 3];
            compute_closest_surface_point_ped(ped.into(), self.veh().read().into(), GPtr::from_raw(a.as_mut_ptr()).cast());
            compute_closest_surface_point_pos(target, self.veh().read().into(), GPtr::from_raw(b.as_mut_ptr()).cast());
            g::<u32>(0x8D_22B0).write(saved);
            route_add(self.route().read(), a);
            b
        } else {
            let saved = g::<u32>(0x8D_22B0).read();
            g::<u32>(0x8D_22B0).write(0x3F33_3333);
            let mut c = [0u32; 3];
            let mut d = [0u32; 3];
            compute_closest_surface_point_ped(ped.into(), self.veh().read().into(), GPtr::from_raw(c.as_mut_ptr()).cast());
            compute_closest_surface_point_pos(target, self.veh().read().into(), GPtr::from_raw(d.as_mut_ptr()).cast());
            g::<u32>(0x8D_22B0).write(saved);
            let ped_pos = vec3(ent_pos(ped.into()));
            set_vec3(ent_pos(ped.into()), c);
            let old_target = vec3(target);
            set_vec3(target, d);
            self.compute_route_round_small_car(ped);
            set_vec3(target, old_target);
            set_vec3(ent_pos(ped.into()), ped_pos);
            let route = self.route().read();
            let mut tmp = [0u32; 0x64 / 4];
            let tp: GPtr<u8> = GPtr::from_raw(tmp.as_mut_ptr()).cast();
            point_route_assign(tp, route);
            wr::<u32>(route, 0, 0);
            route_add(self.route().read(), c);
            for i in 0..rd::<i32>(tp, 0).max(0) as isize {
                route_add(self.route().read(), vec3(tp.byte_add(4 + 12 * i)));
            }
            closest_from_pos(target, self.veh().read().into())
        };
        route_add(self.route().read(), last);
        X87::zero()
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_WALK_ROUND_CAR_COMPUTE_ROUTE_ROUND_BIG_CAR,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_COMPUTE_ROUTE,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_COMPUTE_CRAP_ROUTE,
    HOOK_TASK_COMPLEX_WALK_ROUND_OBJECT_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_CAR_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_OBJECT_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_CAR_COMPUTE_ROUTE_ROUND_SMALL_CAR,
    HOOK_TASK_COMPLEX_WALK_ROUND_CAR_CREATE_ROUTE_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_OBJECT_CREATE_ROUTE_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_CAR_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_COMPUTE_MOVE_DIR,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_OBJECT_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_WALK_ROUND_BUILDING_ATTEMPT_CONTROL_SUB_TASK,
];
