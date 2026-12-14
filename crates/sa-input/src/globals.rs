//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `bInvertMouseY`
    pub static INVERT_MOUSE_Y @ 0xBA6745: u8 = 0;
    /// `bInvertMouseX`
    pub static INVERT_MOUSE_X @ 0xBA6744: u8 = 0;
}
