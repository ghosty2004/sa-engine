//! WRITER-WORLD-2 (batch `world6-3`): `CGarage::IsGarageEmpty` and
//! `CGarage::EntityHasASphereWayOutsideGarage`, `CGarage::RemoveCarsBlockingDoorNotInside`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::{Entity, Vector};
use sa_core::{hook, orig};

use super::common::{vehicle_pool, x};
use crate::bindings::entity_get_col_model as get_col_model;
use crate::bindings::find_objects_intersecting_cube;
use crate::bindings::placeable_allocate_matrix as allocate_matrix;
use crate::bindings::vehicle_can_be_deleted as can_be_deleted;
use crate::bindings::world_remove;
use crate::views::Garage;
use sa_stream::views::ColModel;
use sa_core::bindings::matrix_mul_vec;
use sa_stream::bindings::simple_transform_update_matrix as update_matrix;
orig! {
    /// the deleting destructor (vtable +0)
    fn v_delete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

#[hook]
impl Garage {
    /// The first vehicle of the pool (highest slot first) that touches the garage in 3D with its position outside
    /// it, is not locked and can be deleted, is removed from the world and deleted.
    #[hook(addr = 0x449690, conv = thiscall, name = "CGarage::RemoveCarsBlockingDoorNotInside", this = "CGarage",
           expect = "51 53 55 8B 2D 94 44 B7 00",
           route = "L2", hazards = "heap-writes")]
    pub fn remove_cars_blocking_door_not_inside(self) {
        let pool = vehicle_pool();
        let mut i = pool.size().read();
        while i != 0 {
            // the slot's flag is read before the counter steps down
            let free = pool.is_free(i - 1);
            i -= 1;
            if free {
                continue;
            }
            let vehicle = pool.slot(i);
            if vehicle.is_null() || self.is_entity_touching_3d(vehicle.ptr()) == 0 {
                continue;
            }
            let pos = vehicle.position();
            let (px, py, pz) = (pos.x().read(), pos.y().read(), pos.z().read());
            if self.is_point_inside_garage(px, py, pz) == 0
                && vehicle.is_locked().get() == 0
                && can_be_deleted(vehicle.ptr()) != 0
            {
                world_remove(vehicle.ptr());
                v_delete(vehicle.ptr(), 1);
                return;
            }
        }
    }

    /// True when some collision sphere centre of `e` (through its matrix, allocated from the placement when
    /// missing) lies outside the garage by more than `margin + radius`.
    #[hook(addr = 0x449050, conv = thiscall, name = "CGarage::EntityHasASphereWayOutsideGarage", this = "CGarage",
           expect = "83 EC 10 53 8B 5C 24 18",
           route = "L2", hazards = "heap-writes",
           note = "may allocate the entity's matrix")]
    pub fn entity_has_a_sphere_way_outside_garage(self, e: GPtr<u8>, margin: f32) -> u8 {
        let entity = Entity::from(e);
        let data = ColModel::from(get_col_model(e)).col_data().get();
        let mut i = 0;
        while i < i32::from(data.num_spheres().read()) {
            if !entity.matrix().is_some() {
                allocate_matrix(e.into());
                update_matrix(entity.placement().ptr(), entity.matrix().get().ptr());
            }
            let sphere = data.spheres().get().offset(i as isize);
            let mut out = [0f32; 3];
            let r = matrix_mul_vec(GPtr::from_raw(&mut out as *mut [f32; 3]).cast(), entity.matrix().get().ptr(), sphere.ptr());
            let m = x(margin).fadd_m(data.spheres().get().offset(i as isize).radius().read()).to_f32();
            let r = Vector::from(r);
            if self.is_point_inside_garage_margin(r.x().read(), r.y().read(), r.z().read(), m) == 0 {
                return 1;
            }
            i += 1;
        }
        0
    }

    /// The vehicles and peds (at most 16) whose boxes meet the garage cube; false as soon as one touches the
    /// garage in 3D, else true.
    #[hook(addr = 0x44A9C0, conv = thiscall, name = "CGarage::IsGarageEmpty", this = "CGarage",
           expect = "83 EC 5C 56 57",
           route = "L2", hazards = "uninit-locals",
           note = "the found count is an uninitialised stack word until FindObjectsIntersectingCube writes it (0 here)")]
    pub fn is_garage_empty(self) -> u8 {
        let mut mn = [
            self.min_x().read().to_bits(),
            x(self.min_y().read()).to_f32().to_bits(),
            x(self.base().z().read()).to_f32().to_bits(),
        ];
        let mut mx = [
            self.max_x().read().to_bits(),
            x(self.max_y().read()).to_f32().to_bits(),
            x(self.top_z().read()).to_f32().to_bits(),
        ];
        let mut count: u32 = 0;
        let mut out = [GPtr::<u8>::NULL; 16];
        let p = |v: &mut [u32; 3]| GPtr::from_raw(v as *mut [u32; 3]).cast::<u8>();
        find_objects_intersecting_cube(p(&mut mn), p(&mut mx), GPtr::from_raw(&mut count as *mut u32).cast(), 0x10,
                                       GPtr::from_raw(&mut out as *mut [GPtr<u8>; 16]).cast(), 0, 1, 1, 0, 0);
        let n = count as u16 as i16;
        let mut i: i16 = 0;
        while i < n {
            if self.is_entity_touching_3d(out[i as usize]) != 0 {
                return 0;
            }
            i += 1;
        }
        1
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_GARAGE_IS_GARAGE_EMPTY,
    HOOK_GARAGE_ENTITY_HAS_A_SPHERE_WAY_OUTSIDE_GARAGE,
    HOOK_GARAGE_REMOVE_CARS_BLOCKING_DOOR_NOT_INSIDE,
];
