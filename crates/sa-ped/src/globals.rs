//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    pub static USER_RADIO_TRACK_MANAGER @ 0xB6B970: [u8; 0x1C] = [0; 0x1C];
    /// `bScriptDontDisplayAreaName`
    pub static DONT_DISPLAY_AREA_NAME @ 0xBAA3F8: u8 = 0;
    /// `bScriptDontDisplayVehicleName`
    pub static DONT_DISPLAY_VEHICLE_NAME @ 0xBAA3F9: u8 = 0;
    /// `CHud::m_pHelpMessageToPrint[400]`
    pub static HELP_MESSAGE_TO_PRINT @ 0xBAA480: [u8; 400] = [0; 400];
    /// `m_ItemToFlash`
    pub static ITEM_TO_FLASH @ 0xBAB1DC: u16 = 0;
}
