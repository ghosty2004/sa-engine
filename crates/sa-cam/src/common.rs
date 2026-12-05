//! Helpers shared by the camera modules: raw field access (sa-world's), the x87 machine and compare
//! shorthands, and `TheCamera`.

use crate::views::{Cam, Camera};

pub use sa_world::collision::fpu::Fpu;
pub use sa_world::world::common::{at, f32_of, ftol32, g, rd, wr, x, xi};

sa_core::globals! {
    list GLOBALS;
    pub static THE_CAMERA @ 0xB6F028: [u8; 0xD78] = [0; 0xD78];
}

#[inline]
pub fn the_camera() -> Camera {
    THE_CAMERA.place()
}

/// `&this->m_aCams[i]`.
#[inline]
pub fn cam_of(this: Camera, i: i32) -> Cam {
    this.cams().at(i as usize)
}

/// `&this->m_aCams[this->m_nActiveCam]`.
#[inline]
pub fn active_cam(this: Camera) -> Cam {
    cam_of(this, i32::from(this.active_cam().read()))
}

pub use sa_math::fpu::fbits as k;

pub use sa_math::fpu::fcom_parity as jp;

pub use sa_math::fpu::fcom_any as jne;
