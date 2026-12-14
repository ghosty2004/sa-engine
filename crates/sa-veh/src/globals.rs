//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    pub static HOIST_DOWN_LIMIT @ 0x8D313C: u16 = 0x4E20;
    pub static HOIST_UP_LIMIT @ 0x8D3140: u16 = 0x2710;
    /// `HARRIER_NOZZLE_ROTATE_LIMIT`
    pub static HARRIER_NOZZLE_ROTATE_LIMIT @ 0x8D33C4: i16 = 0x1388;
    /// `PLANE_MIN_PROP_SPEED`
    pub static PLANE_MIN_PROP_SPEED @ 0x8D33CC: f32 = 0.05;
    /// `PLANE_STD_PROP_SPEED`
    pub static PLANE_STD_PROP_SPEED @ 0x8D33D0: f32 = 0.18;
    /// `PLANE_MAX_PROP_SPEED`
    pub static PLANE_MAX_PROP_SPEED @ 0x8D33D4: f32 = 0.34;
    /// `PLANE_ROC_PROP_SPEED`
    pub static PLANE_ROC_PROP_SPEED @ 0x8D33D8: f32 = 0.01;
    /// `DEFAULT_COLLISION_EXTENDLIMIT`
    pub static DEFAULT_COLLISION_EXTENDLIMIT @ 0x8D314C: i16 = 0x9C4;
    /// `m_fTrailerSuspensionForce`
    pub static TRAILER_SUSPENSION_FORCE @ 0x8D3464: f32 = 1.5;
    /// `FRONT_SIZE_ROT_MULT`
    pub static FRONT_SIZE_ROT_MULT @ 0x8D3684: f32 = 0.4;
}
