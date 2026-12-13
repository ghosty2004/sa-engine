//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `ms_lodDistScale`
    pub static LOD_DIST_SCALE @ 0x8CD800: u32 = 0x3F99999A;
    /// `m_f3rdPersonCHairMultY`
    pub static CHAIR_MULT_Y @ 0xB6EC10: f32 = 0.0;
    /// `m_f3rdPersonCHairMultX`
    pub static CHAIR_MULT_X @ 0xB6EC14: f32 = 0.0;
    /// `m_fMouseAccelHorzntl`
    pub static MOUSE_ACCEL_HORZNTL @ 0xB6EC1C: f32 = 0.0;
    /// `gbCineyCamProcessedOnFrame`
    pub static CINEY_CAM_FRAME @ 0xB6EC40: u32 = 0;
}
