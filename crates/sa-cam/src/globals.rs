//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `gPlayerPedVisible`
    pub static G_PLAYER_PED_VISIBLE @ 0x8CC380: u8 = 1;
    /// `fCameraHeadingStepWhenPlayerIsAttached`
    pub static DRIVEBY_TURN @ 0xA44498: u32 = 0;
    /// `fCameraHeadingWhenPlayerIsAttached`
    pub static DRIVEBY_HEADING @ 0xA4449C: u32 = 0;
}
