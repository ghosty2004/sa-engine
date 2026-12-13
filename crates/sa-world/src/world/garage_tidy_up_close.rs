//! `CGarage::TidyUpGarageClose` (0x449D10, batch `writerq-misc-1`): removes wrecked cars and bikes caught by a
//! closing garage door. Not reversed in gta-reversed; ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::Vector;
use sa_core::{hook, orig};

use super::common::{vehicle_pool, STATUS_WRECKED};
use crate::bindings::entity_get_col_model;
use crate::bindings::world_remove;
use crate::views::{DoorState, Garage, VehicleKind};
use sa_stream::views::ColModel;
use sa_core::bindings::matrix_mul_vec;
orig! {
    /// `CVehicle` scalar deleting destructor (vtable slot 0)
    fn vehicle_delete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

#[hook]
impl Garage {
    /// Vehicle pool slots from size - 1 down to 1 (slot 0 is never visited): an occupied automobile or bike that
    /// is wrecked and touches the garage (`IsEntityTouching3D`) is removed (`CWorld::Remove`, then the deleting
    /// destructor with 1) when the door is closed, or when one of its collision spheres (centre through the
    /// vehicle's matrix) is not inside (`IsPointInsideGarage(centre, radius)`; a model without spheres keeps the
    /// vehicle).
    #[hook(addr = 0x449D10, conv = thiscall, name = "CGarage::TidyUpGarageClose", this = "CGarage",
           expect = "83 EC 24 53 55", route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "deletes vehicles (pool / heap)")]
    pub fn tidy_up_garage_close(self) {
        let pool = vehicle_pool();
        let mut i = pool.size().read() - 1;
        while i != 0 {
            // both pool pointers are read before the slot's flag
            let map = pool.byte_map().read();
            let vehicle = pool.slot(i);
            let take = map.byte_add(i as isize).read() & sa_core::pool::FREE == 0
                && !vehicle.is_null()
                && matches!(vehicle.kind().read(), VehicleKind::Automobile | VehicleKind::Bike)
                && vehicle.info().status().get() == STATUS_WRECKED
                && self.is_entity_touching_3d(vehicle.ptr()) != 0;
            if take {
                let mut remove = true;
                if self.door_state().read() != DoorState::Closed {
                    remove = false;
                    let data = ColModel::from(entity_get_col_model(vehicle.ptr())).col_data().get();
                    if data.num_spheres().read() <= 0 {
                        i -= 1;
                        continue;
                    }
                    let mut k = 0;
                    while k < i32::from(data.num_spheres().read()) {
                        let sphere = data.spheres().get().offset(k as isize);
                        let mut c = [0u32; 3];
                        let p = matrix_mul_vec(GPtr::from_raw(c.as_mut_ptr()).cast(), vehicle.matrix().get().ptr(), sphere.ptr());
                        let r = data.spheres().get().offset(k as isize).radius().read();
                        let p = Vector::from(p);
                        if self.is_point_inside_garage_margin(p.x().read(), p.y().read(), p.z().read(), r) == 0 {
                            remove = true;
                        }
                        k += 1;
                    }
                }
                if remove {
                    world_remove(vehicle.ptr());
                    vehicle_delete(vehicle.ptr(), 1);
                }
            }
            i -= 1;
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_TIDY_UP_GARAGE_CLOSE];
