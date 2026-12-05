//! `CGarage::CountCarsInside` (PEDHIT: the player's car near CJ's garage at Grove Street). Ported from the 1.0 US
//! bytes (stub 0x4495F0 → `.HOODLUM` 0x1561400).

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::View;

use super::common::vehicle_pool;
use crate::views::Garage;

#[hook]
impl Garage {
    /// The vehicles of the pool (from the last slot down, free slots skipped) other than `except` whose position
    /// (matrix or placement) `IsPointInsideGarage` accepts.
    #[hook(addr = 0x4495F0, conv = thiscall, name = "thunk_FUN_01561400", expect = "E9 0B 7E 11 01", this = "CGarage",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn count_cars_inside(self, except: GPtr<u8>) -> i32 {
        let pool = vehicle_pool();
        let mut n = 0;
        let mut i = pool.size().read();
        while i != 0 {
            i -= 1;
            if pool.is_free(i) {
                continue;
            }
            let vehicle = pool.slot(i);
            if vehicle.is_null() || vehicle.ptr() == except {
                continue;
            }
            let p = vehicle.position();
            if self.is_point_inside_garage(p.x().read(), p.y().read(), p.z().read()) != 0 {
                n += 1;
            }
        }
        n
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_COUNT_CARS_INSIDE];
