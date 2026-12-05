//! `CTaskSimpleClimb::TestForClimb`, called by every player jump. Ported from the 1.0 US bytes; gta-reversed
//! (`TaskSimpleClimb.cpp`) as a reading aid. x87 arithmetic follows the original's instruction order.

use sa_core::abi::HookReg;
use sa_core::bindings::matrix_mul_vec;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::{Entity, Vector};
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::placeable_allocate_matrix;
use sa_world::views::Ped;

use crate::bindings::climb_scan_to_grab;
use crate::common::*;
use crate::views::TaskSimpleClimb;

sa_core::globals! {
    list GLOBALS;
    /// `CTaskSimpleClimb`'s offsets of the ped from the handhold, along its heading and up, at each stage.
    pub static HANGING_OFFSET_HORZ @ 0x8D2F1C: f32 = -0.4;
    pub static HANGING_OFFSET_VERT @ 0x8D2F20: f32 = -1.1;
    pub static AT_EDGE_OFFSET_HORZ @ 0x8D2F24: f32 = -0.4;
    pub static AT_EDGE_OFFSET_VERT @ 0xC18F78: f32 = 0.0;
    pub static STAND_UP_OFFSET_HORZ @ 0x8D2F28: f32 = 0.15;
    pub static STAND_UP_OFFSET_VERT @ 0x8D2F2C: f32 = 1.0;
    pub static VAULT_OFFSET_HORZ @ 0x8D2F30: f32 = 0.5;
    pub static VAULT_OFFSET_VERT @ 0xC18F7C: f32 = 0.0;
}

const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_OBJECT: u8 = 4;
/// What `climbAngle` is set to when the edge above the handhold is blocked.
const BLOCKED_ANGLE: u32 = 0xC61C_3F9A;

#[hook]
impl TaskSimpleClimb {
    /// Scans for a handhold; nothing found gives null. The handhold of a vehicle, ped or object is local to it
    /// and is turned into world space through its matrix (allocated when missing), its angle plus the entity's
    /// heading. The point at the edge above it is scanned again: something there blocks the climb (the angle
    /// set to -9999.9 and null), else the handhold's entity.
    #[hook(addr = 0x6803A0, conv = cdecl, name = "CTaskSimpleClimb::TestForClimb",
           expect = "8B 44 24 14 8B 4C 24 10",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
           note = "fsin / fcos / fpatan")]
    pub fn test_for_climb(ped: Ped, pos: Vector, angle: GPtr<f32>, surface: GPtr<u8>, launch: u32) -> Option<Entity> {
        let found = climb_scan_to_grab(ped.ptr(), pos.ptr(), angle.cast(), surface, launch, 0, 0, GPtr::NULL);
        let Some(entity) = Option::<Entity>::from(found) else {
            return None;
        };
        let mut local_angle: f32 = angle.read();
        let mut world = [pos.x().read(), pos.y().read(), pos.z().read()];
        let kind = entity.info().kind().get();
        let heading = if kind >= ENTITY_TYPE_VEHICLE && kind <= ENTITY_TYPE_OBJECT {
            if entity.matrix().read().is_none() {
                placeable_allocate_matrix(entity.ptr());
                simple_transform_update_matrix(entity.placement().ptr(), entity.matrix().read().into());
            }
            let mut out = [0f32; 3];
            matrix_mul_vec(
                GPtr::from_raw(out.as_mut_ptr()).cast(),
                entity.matrix().read().into(),
                GPtr::from_raw(world.as_mut_ptr()).cast(),
            );
            world = out;
            let heading = match entity.matrix().read() {
                Some(m) => x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read())),
                None => x(entity.placement().heading().read()),
            };
            heading.fadd_m(local_angle)
        } else {
            x(local_angle)
        };
        let mut edge = [
            heading.fsin().fmul_m(AT_EDGE_OFFSET_HORZ.get()).fsubr_m(world[0]).to_f32(),
            heading.fcos().fmul_m(AT_EDGE_OFFSET_HORZ.get()).fadd_m(world[1]).to_f32(),
            x(AT_EDGE_OFFSET_VERT.get()).fadd_m(world[2]).to_f32(),
        ];
        let mut scratch_pos = [0u32; 3];
        let mut scratch_surface: u32 = 0;
        let blocker = climb_scan_to_grab(
            ped.ptr(),
            GPtr::from_raw(scratch_pos.as_mut_ptr()).cast(),
            GPtr::from_raw(&mut local_angle as *mut f32).cast(),
            GPtr::from_raw(&mut scratch_surface as *mut u32).cast(),
            0,
            1,
            0,
            GPtr::from_raw(edge.as_mut_ptr()).cast(),
        );
        if blocker.is_null() {
            return Some(entity);
        }
        angle.cast::<u32>().write(BLOCKED_ANGLE);
        None
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_CLIMB_TEST_FOR_CLIMB];
