//! `CPedAttractorPedPlacer::PlacePedAtEffect` (0x5EA390, batch `writerq-ai-1`): puts a ped on a ped-attractor effect,
//! facing its use direction. Ported from the 1.0 US bytes (gta-reversed as a reading aid). Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_world::bindings::ped_placement_find_z_coor_for_ped as find_z_coor_for_ped;
use sa_core::bindings::general_get_radian_angle_between_points as radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle as limit_radian_angle;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_core::bindings::matrix_set_unity;
use sa_world::bindings::placeable_allocate_matrix;
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::multiply3x3;
use sa_core::bindings::matrix_assign;
use sa_core::bindings::vector_from_multiply;

use sa_core::field::ptr_of as pa;
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_core::views::MatrixLink;

/// `LimitRadianAngle(f32(GetRadianAngleBetweenPoints(x, y, 0, 0)))` stored as f32.
fn use_angle(dx: u32, dy: u32) -> f32 {
    let a = f32_of(X87::from_f64_exact(radian_angle_between_points(f32::from_bits(dx), f32::from_bits(dy), f32::from_bits(0), f32::from_bits(0)).to_f64()));
    f32_of(X87::from_f64_exact(limit_radian_angle(f32::from_bits(a.to_bits()))))
}

/// `CPedAttractorPedPlacer::PlacePedAtEffect(const C2dEffectPedAttractor& fx, CEntity* entity, CPed* ped, float
/// forward)` (0x5EA390, cdecl, SEH frame for the local `CMatrix`). The local matrix (attached matrix 0, not owned) is
/// `SetUnity` without an entity, else a copy of the entity's matrix (allocated and updated first when it has none).
/// pos = matrix * fx position (`FromMultiply`); use = `Multiply3x3(matrix, fx +0x1C)`; f = `Multiply3x3(matrix, fx
/// +0x28)`; `Multiply3x3(matrix, fx +0x10)` too (result unused). p = (f32(pos.x + f.x*forward), f32(pos.y +
/// f.y*forward), f32(pos.z + f32(f.z*forward))); `FindZCoorForPed(p)`; the ped's position = p (through `fld`/`fstp`
/// for y and z when it has a matrix). angle = `LimitRadianAngle(GetRadianAngleBetweenPoints(use.x, use.y, 0, 0))`:
/// +0x55C and +0x558 = angle, then `SetRotateZOnly(angle)` on the ped's matrix or its heading (+0x10) = angle; the
/// angle is computed a second time and stored to +0x55C and +0x558 again. `~CMatrix` on the local.
#[hook(addr = 0x5EA390, conv = cdecl, name = "CPedAttractorPedPlacer::PlacePedAtEffect", expect = "6A FF 68 78 DA 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the ped's matrix (heap) and its position / rotation fields")]
pub fn place_ped_at_effect(fx: GPtr<u8>, entity: GPtr<u8>, ped: Ped, forward: f32) {
    let entity_view = Entity::from(entity);
    let mut mat = [0u32; 0x48 / 4];
    if entity.is_null() {
        matrix_set_unity(pa(&mut mat));
    } else {
        if !entity_view.matrix().is_some() {
            placeable_allocate_matrix(entity.into());
            simple_transform_update_matrix(entity.byte_add(4), GPtr::<u8>::from(entity_view.matrix().read()));
        }
        matrix_assign(pa(&mut mat), GPtr::<u8>::from(entity_view.matrix().read()));
    }
    let mut pos = [0u32; 3];
    vector_from_multiply(pa(&mut pos), pa(&mut mat), fx);
    let mut v = [rd::<u32>(fx, 0x1C), rd::<u32>(fx, 0x20), rd::<u32>(fx, 0x24)];
    let mut out = [0u32; 3];
    let r = multiply3x3(pa(&mut out), pa(&mut mat), pa(&mut v));
    let use_dir = [rd::<u32>(r, 0), rd::<u32>(r, 4)];
    let mut v = [rd::<u32>(fx, 0x28), rd::<u32>(fx, 0x2C), rd::<u32>(fx, 0x30)];
    let mut out2 = [0u32; 3];
    let r = multiply3x3(pa(&mut out2), pa(&mut mat), pa(&mut v));
    let f = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
    let mut v = [rd::<u32>(fx, 0x10), rd::<u32>(fx, 0x14), rd::<u32>(fx, 0x18)];
    let mut out3 = [0u32; 3];
    multiply3x3(pa(&mut out3), pa(&mut mat), pa(&mut v));
    let fz = x(f[2]).fmul_m(forward).to_f32();
    let pf = |i: usize| f32::from_bits(pos[i]);
    let mut p = [
        x(pf(0)).fadd(x(f[0]).fmul_m(forward)).to_f32().to_bits(),
        x(pf(1)).fadd(x(f[1]).fmul_m(forward)).to_f32().to_bits(),
        x(pf(2)).fadd_m(fz).to_f32().to_bits(),
    ];
    find_z_coor_for_ped(GPtr::<u8>::cast::<f32>(pa(&mut p)));
    let m = ped.matrix().get().ptr();
    if m.is_null() {
        ped.placement().posn().x().bits().write(p[0]);
        ped.placement().posn().y().bits().write(p[1]);
        ped.placement().posn().z().bits().write(p[2]);
    } else {
        MatrixLink::from(m).pos().x().bits().write(p[0]);
        ped.matrix().get().pos().y().write(x(f32::from_bits(p[1])).to_f32());
        ped.matrix().get().pos().z().write(x(f32::from_bits(p[2])).to_f32());
    }
    let a = use_angle(use_dir[0], use_dir[1]);
    ped.aiming_rotation().write(a);
    ped.current_rotation().write(a);
    let m = ped.matrix().get().ptr();
    if m.is_null() {
        ped.placement().heading().write(a);
    } else {
        matrix_set_rotate_z_only(m, f32::from_bits(a.to_bits()));
    }
    let a = use_angle(use_dir[0], use_dir[1]);
    ped.aiming_rotation().write(a);
    ped.current_rotation().write(a);
    matrix_dtor(pa(&mut mat));
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_PLACE_PED_AT_EFFECT];
