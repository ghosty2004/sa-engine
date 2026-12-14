//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    pub static FOLLOW_ROUTE_DEFAULT_TIME @ 0x86FCAC: u32 = 0xC350;
    /// `bScriptHasFadedOut`
    pub static SCRIPT_HAS_FADED_OUT @ 0xA4448A: u8 = 0;
    /// `bMiniGameInProgress`
    pub static HELP_GATE_B @ 0xA444A8: u8 = 0;
    /// `NumberOfExclusiveMissionScripts`
    pub static NUM_EXCLUSIVE_MISSION_SCRIPTS @ 0xA444B8: u16 = 0;
    /// `NumberOfIntroRectanglesThisFrame`
    pub static NUM_SCRIPT_RECTS @ 0xA44B5C: u16 = 0;
    /// `UseTextCommands`
    pub static USE_TEXT_COMMANDS @ 0xA44B67: u8 = 0;
    /// `OnAMissionFlag`
    pub static ON_A_MISSION_FLAG @ 0xA476AC: u32 = 0;
    /// `bAddNextMessageToPreviousBriefs`
    pub static ADD_NEXT_MESSAGE_TO_PREVIOUS_BRIEFS @ 0xA4448B: u8 = 0;
    /// `bDisplayNonMiniGameHelpMessages`
    pub static DISPLAY_NON_MINIGAME_HELP @ 0xA444A7: u8 = 0;
}
