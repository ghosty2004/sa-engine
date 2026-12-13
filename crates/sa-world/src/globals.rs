//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `bPlayerIsOffTheMap`
    pub static SCRIPTS_PLAYER_OFF_THE_MAP @ 0xA444A4: u8 = 0;
    /// `unk`
    pub static STATS_CURRENT_ID @ 0xB794CC: i16 = 0;
}
