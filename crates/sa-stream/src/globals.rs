//! Globals several modules of the crate use: one definition each (ADR-001).

sa_core::globals! {
    list GLOBALS;
    /// `ms_colModelWeapon`
    pub static COL_MODEL_WEAPON @ 0x968FD0: u32 = 0;
    /// `ms_bRenderOutsideTunnels`
    pub static RENDERER_FLAG_B745C1 @ 0xB745C1: u8 = 0;
    /// `m_loadingPriority`
    pub static RENDERER_LOADING_PRIORITY @ 0xB76850: u8 = 0;
}
