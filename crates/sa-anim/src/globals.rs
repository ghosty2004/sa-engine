//! Globals several modules of the crate use: one definition each (ADR-001).
use sa_core::mem::GPtr;

sa_core::globals! {
    list GLOBALS;
    /// `CCarCtrl::CarDensityMultiplier`
    pub static CAR_DENSITY_MULTIPLIER @ 0x8A5B20: f32 = 1.0;
    pub static GUN_FLASH_AXIS @ 0x8D232C: u8 = 0;
    /// `CPopulation::PedDensityMultiplier`
    pub static PED_DENSITY_MULTIPLIER @ 0x8D2530: f32 = 1.0;
    /// `gpAnimBlendClump`
    pub static ANIM_BLEND_CLUMP @ 0xB4EA0C: GPtr<u8> = GPtr::NULL;
    /// `ms_pCutsceneDir`
    pub static CUTSCENE_DIR @ 0xB5F848: GPtr<u8> = GPtr::NULL;
    /// `ms_animLoaded`
    pub static ANIM_LOADED @ 0xB5F850: u8 = 0;
    /// `ms_useLodMultiplier`
    pub static B5F853 @ 0xB5F853: u8 = 0;
    /// `ms_wasCutsceneSkipped`
    pub static SKIP_B @ 0xB5F854: u8 = 0;
    /// `ms_numAppendObjectNames`
    pub static APPEND_COUNT @ 0xB5F858: i32 = 0;
    /// `restoreEverythingAfterCutscene`
    pub static EVERYTHING_REMOVED @ 0xB5F85C: u8 = 0;
    /// `ClumpOffset`: the anim blend plugin's offset in an `RpClump` (sa-anim's)
    pub static ANIM_BLEND_CLUMP_OFFSET @ 0xB5F878: u32 = 0;
    pub static FOUND_FRAME @ 0xB5F87C: u32 = 0;
    /// `bProcessCutsceneOnly`
    pub static PROCESS_CUTSCENE_ONLY @ 0xB7CD6D: u8 = 0;
    /// `CHud::m_BigMessage[1][0]` (cleared when a cutscene is skipped)
    pub static BIG_MESSAGE_1 @ 0xBAAD40: u8 = 0;
    /// `g_bCutSceneFinishing`
    pub static FINISHING @ 0xBC1CF8: u8 = 0;
    /// `m_fPrevCarDensity`
    pub static PREV_CAR_DENSITY @ 0xBC1D68: u32 = 0;
    /// `m_fPrevPedDensity`
    pub static PREV_PED_DENSITY @ 0xBC1D6C: u32 = 0;
    /// `ms_numAttachObjectToBones`
    pub static ATTACH_COUNT @ 0xBC2A30: u32 = 0;
    /// `ms_cutsceneTimerS`
    pub static CUTSCENE_TIMER @ 0xBC3F08: f32 = 0.0;
    /// `ms_cutscenePlayStatus`
    pub static BC3FE0 @ 0xBC3FE0: u32 = 0;
    /// `ms_numCutsceneObjs`
    pub static OBJ_COUNT @ 0xBC3FE4: u32 = 0;
    /// `ms_numLoadObjectNames`
    pub static MODEL_COUNT @ 0xBC3FE8: u32 = 0;
    /// `ms_numTextOutput`
    pub static TEXT_COUNT @ 0xBC3FEC: u32 = 0;
    /// `ms_currTextOutput`
    pub static TEXT_CURR @ 0xBC3FF0: u32 = 0;
    /// `ms_numUncompressedCutsceneAnims`
    pub static UNCOMPRESSED_COUNT @ 0xBC3FF4: i32 = 0;
    /// `ms_iNumHiddenEntities`
    pub static HIDDEN_COUNT @ 0xBC3FF8: u32 = 0;
    /// `ms_iNumParticleEffects`
    pub static FX_COUNT @ 0xBC3FFC: u32 = 0;
    /// `m_PrevExtraColour`
    pub static PREV_EXTRA @ 0xBC4000: u32 = 0;
    /// `m_PrevExtraColourOn`
    pub static PREV_EXTRA_ON @ 0xBC4004: u8 = 0;
    /// `m_bDontClearZone`
    pub static BC4005 @ 0xBC4005: u8 = 0;
    /// `dataFileLoaded`
    pub static DATA_FILE_LOADED @ 0xBC4006: u8 = 0;
    /// `NodeNamePlugin` offset in RwFrame (`gPluginOffset`, .bss)
    pub static NODE_NAME_OFFSET @ 0xC87C5C: i32 = 0;
    /// `ms_cutsceneName`
    pub static NAME @ 0xBC3F0C: [i8; 8] = [0; 8];
}
