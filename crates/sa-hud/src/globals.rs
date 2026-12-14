//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `HideAllFrontEndMapBlips`
    pub static HIDE_ALL_FRONT_END_MAP_BLIPS @ 0xA444A1: u8 = 0;
    /// `RadarZoomValue`
    pub static SCRIPTS_RADAR_ZOOM_VALUE @ 0xA444A3: u8 = 0;
    pub static MOUSE_ACCEL_MIN @ 0xBA672C: f32 = 0.0;
}
