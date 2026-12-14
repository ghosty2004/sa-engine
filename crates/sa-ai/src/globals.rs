//! Globals several modules of the crate use: one definition each (ADR-001).
use sa_core::mem::GPtr;

sa_core::globals! {
    list GLOBALS;
    pub static SEEK_B @ 0x859E30: u32 = 0x40000000;
    pub static SEEK_C @ 0x859E34: u32 = 0x40000000;
    pub static SEEK_A @ 0x85BACC: u32 = 0x3F800000;
    pub static FLEE_POINT_A @ 0x86F648: u32 = 0x42700000;
    pub static FLEE_ENT_A @ 0x86F660: u32 = 0xF4240;
    pub static FLEE_ENT_B @ 0x86F664: u32 = 0x3E8;
    pub static FLEE_ENT_C @ 0x86F668: u32 = 0x3F800000;
    pub static FLEE_TIME @ 0x86F674: u32 = 0xF4240;
    pub static FLEE_ANY_A @ 0x86F684: u32 = 0xFA0;
    pub static FLEE_ANY_B @ 0x86F688: u32 = 0xFA0;
    pub static FLEE_ANY_C @ 0x86F68C: u32 = 0x41A00000;
    pub static STR_GANGS @ 0x86F92C: u32 = 0x676E6167;
    pub static HEADING_A @ 0x86FC7C: u32 = 0x3F000000;
    pub static HEADING_B @ 0x86FC80: u32 = 0x3E4CCCCD;
    pub static K_ROUTE_RADIUS @ 0x86FC98: u32 = 0x3F000000;
    pub static K_ROUTE_SLOW @ 0x86FC9C: u32 = 0x40A00000;
    pub static ROUTE_SLOW_DOWN @ 0x86FCA4: u32 = 0x40400000;
    pub static ROUTE_HEIGHT_CHANGE @ 0x86FCA8: u32 = 0x40000000;
    /// `ms_iActiveSequence`
    pub static ACTIVE_SEQUENCE @ 0x8D2E98: u32 = 0xFFFFFFFF;
    /// `ms_nMaxSlowFallFrames`
    pub static MAX_SLOW_FALL_FRAMES @ 0x8D2EF8: i32 = 10;
    pub static CLIMB_MIN_FOR_STRETCH_GRAB @ 0x8D2F34: f32 = 1.4;
    /// `m_SettingUpConversationNumNodes`
    pub static NUM_TEMP_NODES @ 0x9691C8: i32 = 0;
    /// `m_SettingUpConversationPed`
    pub static SETUP_PED @ 0x9691CC: GPtr<u8> = GPtr::NULL;
    /// `m_Conversations`
    pub static CONVERSATIONS @ 0x9691D8: u8 = 0;
    /// `m_aTempNodes`
    pub static TEMP_NODES @ 0x969360: u8 = 0;
    /// `LastMissionPassedTime`
    pub static LAST_MISSION_PASSED_TIME @ 0xA476A8: u32 = 0;
    pub static CONVERSATION_LENGTH @ 0xB613E8: u16 = 0;
    /// `ms_iNoOfPlayerKills`
    pub static I_NO_OF_PLAYER_KILLS @ 0xC098EC: u32 = 0;
    /// `ms_fThresholdDotProduct`
    pub static THRESHOLD_DOT_PRODUCT @ 0xC0B034: f32 = 0.0;
    /// `STAND_STILL_TIME`
    pub static STAND_STILL_TIME @ 0x86DB24: u32 = 0x4E20;
}
