//! `CEventHandler::ComputeVehiclePotentialCollisionResponse` (batch `intro-ai-5`): a ped about to be run over steps,
//! dives, raises its hands or shakes a fist. Ported from the 1.0 US bytes (gta-reversed rewrote the geometry; the
//! bytes win). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::bbox_planes as geometry_compute_entity_bbox_planes;
use crate::bindings::compute_entity_bounding_box_corners as geometry_compute_entity_bbox_corners;
use crate::bindings::evasive_step_ctor;
use sa_world::bindings::hands_up_ctor;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::general_random_int_in_range;
use sa_core::bindings::random_float_in_range as general_random_float_in_range;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::achieve_heading_ctor;
use sa_world::bindings::flee_entity_ctor;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::placeable_set_heading;
use sa_world::bindings::player_ped_annoy_player_ped;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use sa_world::bindings::shake_fist_ctor;
use sa_world::bindings::dive_and_get_up_ctor as evasive_dive_and_get_up_ctor;
use crate::views::EventHandler;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE;
use sa_core::rdata::THREE;
use sa_core::rdata::FIFTY;
use sa_core::rdata::SEVEN_TENTHS;
use sa_core::rdata::ZERO_POINT_175;
use sa_core::rdata::TWO_AT_86C8C8;
use sa_core::rdata::ONE_TWENTIETH_AT_86C8CC;
use sa_core::rdata::THREE_TENTHS_AT_86C8D0;
use crate::globals::FLEE_ENT_B;
use crate::globals::FLEE_ENT_C;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
use sa_core::shared_globals::G_IK_CHAIN_MAN;
use crate::views::PedIntelligence;
orig! {
    /// `CEvent::GetEventType` (vtable +4)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CPedGeometryAnalyser::ComputeMoveDirToAvoidEntity(const CPed&, CEntity&, CVector& out)` (0x5F3730)
    fn geometry_compute_move_dir_to_avoid_entity(ped: Ped, e: GPtr<u8>, out: GPtr<u8>) = cdecl 0x5F3730 => unported;
}

/// The two look-at names ("CompVhclPotCollResp", "CompVehiclePotCollResp")
const S_PLAYER_LOOK: u32 = 0x85BAB8;
const S_PED_LOOK: u32 = 0x85BA9C;
const FLEE_ENT_DIST: usize = 0xC18CE4;

use sa_core::field::gr32 as gu;

fn ped(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    GPtr::<u8>::from(event_handler.ped().read())
}

use sa_world::world::common::entity_pos as pos_ptr;
use sa_world::views::Ped;

fn new_task(size: u32, ctor: impl FnOnce(GPtr<u8>) -> GPtr<u8>) -> GPtr<u8> {
    let t = task_new(size);
    if t.is_null() { t } else { ctor(t) }
}

fn set(this: GPtr<u8>, t: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    event_handler.event_response_task().set_raw(t);
}

/// `LimitRadianAngle(GetRadianAngleBetweenPoints(vehicle.xy, ped.xy))`, stored as f32 (the original's `fstp`).
fn heading_to_vehicle(this: GPtr<u8>, veh: GPtr<u8>) -> f32 {
    let pp = pos_ptr(ped(this));
    let vp = pos_ptr(veh);
    let a = f32_of(X87::from_f64_exact(general_get_radian_angle_between_points(
        f32::from_bits(rd::<u32>(vp, 0)), f32::from_bits(rd::<u32>(vp, 4)), f32::from_bits(rd::<u32>(pp, 0)), f32::from_bits(rd::<u32>(pp, 4)),
    ).to_f64()));
    f32_of(X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(a.to_bits()))))
}

fn x87_abs(v: X87) -> X87 {
    v.fabs()
}

/// `CEventHandler::ComputeVehiclePotentialCollisionResponse(CEventPotentialGetRunOver*, CTask*, CTask*)` (0x4C0BD0,
/// thiscall, `ret 0xC`). Event +0x14 the vehicle; nothing without it or when the ped is in a vehicle.
/// - `vehInFront` = (vehicle − ped)·pedForward > 0 (x87). The vehicle's bounding corners at the ped's height
///   (`ComputeEntityBoundingBoxCorners` into A[4]), its planes (`ComputeEntityBoundingBoxPlanes`, unused here) and the
///   avoid direction (`ComputeMoveDirToAvoidEntity` → `dir`). The original first runs the `eh vector constructor
///   iterator` with the no-op `CVector` constructor over two 4-vector stack arrays (no effect; not reproduced).
/// - The front edge's midpoint: `(A0 + A3) / 2` when `speedAlong = forward·moveSpeed > 0`, else `(A1 + A2) / 2`;
///   `along` / `side` = (ped − midpoint) projected on the vehicle's forward / right axes (f32).
/// - Player: `|along| < 3`, `|along| > |speedAlong · 50|`, player data +0x14 < 1, not looking already →
///   `AnnoyPlayerPed(false)`, `LookAt("CompVhclPotCollResp", ped, vehicle, 1500, -1, NULL, true, 0.25, 500, 3,
///   false)`, and with no weapon or weapon 5 / 0x16 / 0x17 / 0x1C, +0x30 = `CTaskSimpleShakeFist`.
/// - Other peds, `|along| < |2 · speedAlong · 50|`: `r = rand(0, 1)`. `|speedAlong| > 0.3`: margin 0.175 and the
///   thresholds (0.2, 0.1, 0.05) (nothing more when the margin is not above 0); else `|speedAlong| > 0.05`: margin 0.7,
///   thresholds (0.1, 0.05, 0.02); else nothing.
///   - `vehInFront`: `halfWidth(model bbox max.x) − margin < |side|`: `r < t0 / 2` → the target headings (+0x55C) =
///     the heading to the vehicle and `CTaskSimpleShakeFist`, else `CTaskComplexEvasiveStep(vehicle, &dir)`. Not
///     below: `r < t0` → both headings (+0x558 / +0x55C) and `SetHeading` = that heading,
///     `CTaskSimpleHandsUp(3000)`; else `CTaskComplexEvasiveDiveAndGetUp(vehicle, 0, &dir, true)`.
///   - Not in front: `r > t1` and the vehicle's +0x514 == 0 → NULL; else `r > t2` → the evasive step, else the dive.
/// - Other peds farther along: a vehicle of status 0 with +0x514 set, a mission ped (+0x484 == 1) whose current
///   event (intelligence +0x40, else +0x3C) is not of type 0xC: `n = rand(0, 1000)`: below 25 for a non-cop →
///   `CTaskComplexFleeEntity(vehicle, false, <dist>, 750 + rand(0, 500), <defaults>)`; below 100 → a sequence of
///   `CTaskSimpleAchieveHeading(heading to the vehicle)` and a shaken fist; below 200 → the achieve-heading task and
///   `LookAt("CompVehiclePotCollResp", ped, vehicle, 1300, ...)`; below 400 → the look only.
#[hook(addr = 0x4c0bd0, conv = thiscall, name = "CEventHandler::ComputeVehiclePotentialCollisionResponse", expect = "64 A1 00 00 00 00",
       this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk",
       note = "the two no-op eh vector constructor calls over stack arrays are not reproduced")]
#[allow(clippy::too_many_lines)]
pub fn handler_compute_vehicle_potential_collision_response(this: GPtr<u8>, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    let veh = rd::<GPtr<u8>>(e, 0x14);
    if veh.is_null() || rd::<u32>(ped(this), 0x46C) & 0x100 != 0 {
        return;
    }
    let mi = g::<GPtr<u8>>(0xA9_B0C8 + 4 * (i32::from(rd::<i16>(veh, 0x22)) as usize)).read();
    let half_width = rd::<f32>(rd::<GPtr<u8>>(mi, 0x14), 0xC);
    let p = ped(this);
    let pm = rd::<GPtr<u8>>(p, 0x14);
    let pp = pos_ptr(p);
    let vp = pos_ptr(veh);
    let dz = x(rd::<f32>(vp, 8)).fsub_m(rd::<f32>(pp, 8));
    let dy = x(rd::<f32>(vp, 4)).fsub_m(rd::<f32>(pp, 4));
    let dx = x(rd::<f32>(vp, 0)).fsub_m(rd::<f32>(pp, 0));
    let s = dy.fmul_m(rd::<f32>(pm, 0x14)).fadd(dz.fmul_m(rd::<f32>(pm, 0x18)));
    let veh_in_front = !s.fadd(dx.fmul_m(rd::<f32>(pm, 0x10))).fcom(x(ZERO.get())).test_any(0x41);
    let mut corners = [0u32; 12];
    let mut normals = [0u32; 12];
    let mut ds = [0u32; 4];
    let mut dir = [0u32; 3];
    let cp: GPtr<u8> = GPtr::from_raw(corners.as_mut_ptr()).cast();
    let dirp: GPtr<u8> = GPtr::from_raw(dir.as_mut_ptr()).cast();
    geometry_compute_entity_bbox_corners(rd::<u32>(pos_ptr(ped(this)), 8), veh, cp);
    geometry_compute_entity_bbox_planes(rd::<u32>(pos_ptr(ped(this)), 8), veh, GPtr::from_raw(normals.as_mut_ptr()).cast(),
                                        GPtr::from_raw(ds.as_mut_ptr()).cast());
    geometry_compute_move_dir_to_avoid_entity(Ped::from(ped(this)), veh, dirp);
    let c = |i: isize, k: isize| rd::<f32>(cp, 0xC * i + 4 * k);
    let half = HALF.get();
    let mid = |a: isize, b: isize| {
        let zs = f32_of(x(c(a, 2)).fadd_m(c(b, 2)));
        [f32_of(x(c(a, 0)).fadd_m(c(b, 0)).fmul_m(half)), f32_of(x(c(a, 1)).fadd_m(c(b, 1)).fmul_m(half)), f32_of(x(zs).fmul_m(half))]
    };
    let m03 = mid(3, 0);
    let m12 = mid(2, 1);
    let vm = rd::<GPtr<u8>>(veh, 0x14);
    let sa = x(rd::<f32>(vm, 0x18)).fmul_m(rd::<f32>(veh, 0x4C))
        .fadd(x(rd::<f32>(vm, 0x14)).fmul_m(rd::<f32>(veh, 0x48)))
        .fadd(x(rd::<f32>(vm, 0x10)).fmul_m(rd::<f32>(veh, 0x44)));
    let speed_along = f32_of(sa);
    let front = if sa.fcom(x(ZERO.get())).test_any(0x41) { m12 } else { m03 };
    let pp = pos_ptr(ped(this));
    let px = x(rd::<f32>(pp, 0)).fsub_m(front[0]);
    let py = x(rd::<f32>(pp, 4)).fsub_m(front[1]);
    let pz = x(rd::<f32>(pp, 8)).fsub_m(front[2]);
    let along = f32_of(pz.fmul_m(rd::<f32>(vm, 0x18)).fadd(py.fmul_m(rd::<f32>(vm, 0x14))).fadd(px.fmul_m(rd::<f32>(vm, 0x10))));
    let side = f32_of(pz.fmul_m(rd::<f32>(vm, 8)).fadd(py.fmul_m(rd::<f32>(vm, 4))).fadd(px.fmul_m(rd::<f32>(vm, 0))));

    if ped_is_player(ped(this)) != 0 {
        let p = ped(this);
        let a_along = x87_abs(x(along));
        if a_along.fcom(x(THREE.get())).test_parity(0x05) {
            return;
        }
        let lim = x87_abs(x(speed_along).fmul_m(FIFTY.get()));
        if a_along.fcom(lim).test_any(0x41) {
            return;
        }
        if x(rd::<f32>(rd::<GPtr<u8>>(p, 0x480), 0x14)).fcom(x(ONE.get())).test_parity(0x05) {
            return;
        }
        if ik_is_looking(G_IK_CHAIN_MAN.ptr().cast(), p) != 0 {
            return;
        }
        player_ped_annoy_player_ped(p, 0);
        ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(S_PLAYER_LOOK as usize), ped(this), veh, 1500, (-1i32 as u32) as i32, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 500, 3, 0);
        let pd = ped(this);
        let w = rd::<u32>(pd, 0x5A0 + 0x1C * isize::from(rd::<i8>(pd, 0x718)));
        if [0, 5, 0x16, 0x17, 0x1C].contains(&w) {
            event_handler.partial_anim_task().set_raw(new_task(0x10, shake_fist_ctor));
        }
        return;
    }
    let t = x87_abs(x(TWO_AT_86C8C8.get()).fmul_m(speed_along).fmul_m(FIFTY.get()));
    if !x87_abs(x(along)).fcom(t).test_parity(0x05) {
        let r = X87::from_f64_exact(general_random_float_in_range(0.0, 1.0).to_f64());
        let a_speed = x87_abs(x(speed_along));
        let (margin, t0, t1, t2);
        if !a_speed.fcom(x(THREE_TENTHS_AT_86C8D0.get())).test_any(0x41) {
            margin = x(ZERO_POINT_175.get());
            (t2, t1, t0) = (0.05f32, 0.1f32, 0.2f32);
            if x(ZERO_POINT_175.get()).fcom(x(ZERO.get())).test_any(0x41) {
                return;
            }
        } else if a_speed.fcom(x(ONE_TWENTIETH_AT_86C8CC.get())).test_any(0x41) {
            return;
        } else {
            margin = x(SEVEN_TENTHS.get());
            (t2, t1, t0) = (0.02f32, 0.05f32, 0.1f32);
        }
        if veh_in_front {
            let a_side = x87_abs(x(side));
            if !x(half_width).fsub(margin).fcom(a_side).test_parity(0x05) {
                if !r.fcom(x(t0).fmul_m(half)).test_parity(0x05) {
                    let h = heading_to_vehicle(this, veh);
                    wr::<f32>(ped(this), 0x55C, h);
                    set(this, new_task(0x10, shake_fist_ctor));
                } else {
                    set(this, new_task(0x1C, |t| evasive_step_ctor(t, veh, dirp)));
                }
            } else if !r.fcom(x(t0)).test_parity(0x05) {
                let h = heading_to_vehicle(this, veh);
                wr::<f32>(ped(this), 0x55C, h);
                wr::<f32>(ped(this), 0x558, h);
                placeable_set_heading(ped(this), f32::from_bits(h.to_bits()));
                set(this, new_task(0x34, |t| hands_up_ctor(t, 3000)));
            } else {
                set(this, new_task(0x24, |t| evasive_dive_and_get_up_ctor(t, veh, 0, dirp, 1)));
            }
            return;
        }
        if !r.fcom(x(t1)).test_any(0x41) && rd::<u32>(veh, 0x514) == 0 {
            set(this, GPtr::NULL);
            return;
        }
        if !r.fcom(x(t2)).test_any(0x41) {
            set(this, new_task(0x1C, |t| evasive_step_ctor(t, veh, dirp)));
        } else {
            set(this, new_task(0x24, |t| evasive_dive_and_get_up_ctor(t, veh, 0, dirp, 1)));
        }
        return;
    }
    if rd::<u8>(veh, 0x36) & 0xF8 != 0 || rd::<u8>(ped(this), 0x484) != 1 {
        return;
    }
    let intel = rd::<GPtr<u8>>(ped(this), 0x47C);
    let mut ev = GPtr::<u8>::from(PedIntelligence::from(intel).event_handler().history().current_temp_event().read());
    if ev.is_null() {
        ev = GPtr::<u8>::from(PedIntelligence::from(intel).event_handler().history().current_non_temp_event().read());
    }
    if rd::<u32>(veh, 0x514) == 0 {
        return;
    }
    if !ev.is_null() && v_event_type(ev) == 0xC {
        return;
    }
    let n = general_random_int_in_range(0, 1000);
    if n < 25 && rd::<i32>(ped(this), 0x598) != 6 {
        let time = general_random_int_in_range(0, 500) + 750;
        set(this, new_task(0x3C, |t| flee_entity_ctor(t, veh, 0, gu(FLEE_ENT_DIST), time as u32, FLEE_ENT_B.get(), FLEE_ENT_C.get())));
        return;
    }
    if n < 100 {
        let seq = new_task(0x40, sequence_ctor);
        set(this, seq);
        let h = heading_to_vehicle(this, veh);
        sequence_add_task(seq, new_task(0x18, |t| achieve_heading_ctor(t, f32::from_bits(h.to_bits()), HEADING_A.get(), HEADING_B.get())));
        sequence_add_task(seq, new_task(0x10, shake_fist_ctor));
        return;
    }
    if n < 200 {
        let h = heading_to_vehicle(this, veh);
        set(this, new_task(0x18, |t| achieve_heading_ctor(t, f32::from_bits(h.to_bits()), HEADING_A.get(), HEADING_B.get())));
        ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(S_PED_LOOK as usize), ped(this), veh, 1300, (-1i32 as u32) as i32, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 500, 3, 0);
        return;
    }
    if n < 400 {
        ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(S_PED_LOOK as usize), ped(this), veh, 1300, (-1i32 as u32) as i32, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 500, 3, 0);
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_HANDLER_COMPUTE_VEHICLE_POTENTIAL_COLLISION_RESPONSE];
