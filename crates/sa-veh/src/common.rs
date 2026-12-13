//! Helpers shared by the PORT-VEH modules: raw field access (sa-world's), x87 shorthands, `rand()` with
//! its original call site, and the `orig!` declarations several modules call.


pub use sa_world::world::common::{at, f32_of, ftol32, g, rd, wr, x, xi};

pub use sa_core::crt::rand_at;

pub use sa_pop::common::rand_frac;
pub use sa_math::fpu::fcom_any as jne_mask;

pub use sa_math::fpu::ge_or_nan as jp5;

pub use sa_pop::common::model_info;
/// A C++ `bool` result in AL.
#[inline]
pub fn b(v: bool) -> u8 {
    u8::from(v)
}

pub use sa_world::bindings::entity_get_col_model;

/// The model info of a vehicle model, read from `CModelInfo::ms_modelInfoPtrs` without a null test.
#[inline]
pub fn vehicle_model_info(model: i32) -> sa_stream::views::VehicleModelInfo {
    model_info(model).into()
}
