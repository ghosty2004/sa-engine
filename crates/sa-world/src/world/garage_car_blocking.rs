//! WRITER-CLIMB (batch `climb-5`): `CGarage::IsEntityTouching3D` (0x448EE0) and the garage's "a car blocks the
//! door" test (0x4494F0, a `.HOODLUM` stub into 0x156D610; gta-reversed's `CGarage::IsAnyCarBlockingDoor`), reached
//! when CJ is near his garage. Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_stream::shared::model_infos;

use super::common::{vehicle_pool, x};
use crate::bindings::entity_get_col_model;
use crate::bindings::placeable_get_matrix;
use crate::views::Garage;
use sa_stream::views::ColModel;
use sa_core::bindings::matrix_mul_vec;

#[hook]
impl Garage {
    /// Over the vehicle pool from the last slot down, every used slot whose vehicle `IsEntityTouching3D` this
    /// garage: any collision sphere centre (through the vehicle matrix) with its radius `IsPointInsideGarage`
    /// gives true (the sphere count, a signed word, is re-read per sphere). Otherwise false.
    #[hook(addr = 0x4494F0, conv = thiscall, name = "thunk_FUN_0156d610", this = "CGarage",
           expect = "E9 1B 41 12 01",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
    pub fn is_any_car_blocking_door(self) -> u8 {
        let pool = vehicle_pool();
        let mut i = pool.size().read();
        while i != 0 {
            i -= 1;
            if pool.is_free(i) {
                continue;
            }
            let vehicle = pool.slot(i);
            if vehicle.is_null() {
                continue;
            }
            if self.is_entity_touching_3d(vehicle.ptr()) == 0 {
                continue;
            }
            let col = ColModel::from(entity_get_col_model(vehicle.ptr())).col_data().get();
            let mut j = 0i32;
            while j < i32::from(col.num_spheres().read()) {
                let sphere = col.spheres().get().offset(j as isize);
                let mut out = [0u32; 3];
                let r = matrix_mul_vec(GPtr::from_raw(out.as_mut_ptr()).cast(), vehicle.matrix().get().ptr(), sphere.ptr());
                let radius = col.spheres().get().offset(j as isize).radius().read();
                let r = sa_core::views::Vector::from(r);
                if self.is_point_inside_garage_margin(r.x().read(), r.y().read(), r.z().read(), radius) != 0 {
                    return 1;
                }
                j += 1;
            }
        }
        0
    }

    /// With `r` the entity's model collision radius (kept in the entity argument slot), false when the entity's
    /// position lies outside the garage box grown by `r` on any axis (`min - r > p` or `r + max < p`, ordered).
    /// Otherwise true as soon as one collision sphere (centre through `GetMatrix()`, its radius)
    /// `IsPointInsideGarage`; false when none does.
    #[hook(addr = 0x448EE0, conv = thiscall, name = "CGarage::IsEntityTouching3D", this = "CGarage",
           expect = "83 EC 10 53 8B 5C 24 18",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
    pub fn is_entity_touching_3d(self, e: GPtr<u8>) -> u8 {
        let entity = Entity::from(e);
        let info = model_infos().at(entity.model_index().read() as i16 as usize).get();
        let r = info.col_model().get().bound_sphere().radius().read();
        let coord = |k: usize| {
            let p = entity.position();
            [p.x(), p.y(), p.z()][k].read()
        };
        let axes = [(self.min_x(), self.max_x(), 0), (self.min_y(), self.max_y(), 1), (self.base().z(), self.top_z(), 2)];
        for (lo, hi, k) in axes {
            if !x(lo.read()).fsub_m(r).fcom(x(coord(k))).test_any(0x41) {
                return 0;
            }
            if !x(r).fadd_m(hi.read()).fcom(x(coord(k))).test_parity(0x05) {
                return 0;
            }
        }
        let col = ColModel::from(entity_get_col_model(e)).col_data().get();
        let mut j = 0i32;
        while j < i32::from(col.num_spheres().read()) {
            let sphere = col.spheres().get().offset(j as isize);
            let m = placeable_get_matrix(e);
            let mut out = [0u32; 3];
            let c = sa_core::views::Vector::from(matrix_mul_vec(GPtr::from_raw(out.as_mut_ptr()).cast(), m, sphere.ptr()));
            let radius = col.spheres().get().offset(j as isize).radius().read();
            if self.is_point_inside_garage_margin(c.x().read(), c.y().read(), c.z().read(), radius) != 0 {
                return 1;
            }
            j += 1;
        }
        0
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_IS_ANY_CAR_BLOCKING_DOOR, HOOK_GARAGE_IS_ENTITY_TOUCHING_3D];
