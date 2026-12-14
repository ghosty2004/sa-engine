//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `DbgFlag`
    pub static DBG_FLAG @ 0x859CF8: u8 = 0;
    /// `bDrawSubtitlesBeforeFade`
    pub static DISPLAY_BRIEF_FLAG @ 0xA44488: u8 = 0;
    /// `bDrawOddJobTitleBeforeFade`
    pub static DRAW_ODDJOB_TITLE_BEFORE_FADE @ 0xA44489: u8 = 0;
    /// `bDrawCrossHair`
    pub static PHOTO_CAMERA_EFFECT @ 0xA44490: i32 = 0;
    /// `MessageWidth`
    pub static MSG_FORMAT_X @ 0xA44B60: u16 = 0;
    /// `MessageCentre`
    pub static MSG_FORMAT_WIDTH @ 0xA44B64: u16 = 0;
    /// `bUseMessageFormatting`
    pub static MSG_FORMAT_FLAG @ 0xA44B66: u8 = 0;
    /// `NumberOfIntroTextLinesThisFrame`
    pub static NUM_INTRO_TEXT_LINES @ 0xA44B68: u16 = 0;
    /// `StreamAfterRainTimer`
    pub static STREAM_AFTER_RAIN_TIMER @ 0x8D5EAC: i32 = 0x320;
    /// `MAX_DISTANCE_PED_SHADOWS`
    pub static MAX_DISTANCE_PED_SHADOWS @ 0x8D5240: f32 = 15.0;
}
