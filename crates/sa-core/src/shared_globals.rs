//! Globals whose classes live in higher crates but which sa-core's ports also read or write: declared once,
//! here, and re-exported by the owning crates.
use crate::mem::GPtr;


/// `TOTAL_CHEATS`
pub const NUM_CHEATS: usize = 92;

crate::globals! {
    list GLOBALS;
    /// `gCrossHair[2]` (`CWeaponEffects`, 0x2C each; sa-weapon's effects)
    pub static CROSS_HAIRS @ 0xC8A838: [u8; 2 * 0x2C] = [0; 2 * 0x2C];
    /// `TheCamera` (its view is sa-cam's)
    pub static THE_CAMERA @ 0xB6F028: [u8; 0xD78] = [0; 0xD78];
    /// `AudioEngine` (its view is sa-audio's)
    pub static AUDIO_ENGINE @ 0xB6BC90: [u8; 0x1FD8] = [0; 0x1FD8];
    /// `gFireManager` (its view is sa-weapon's)
    pub static FIRE_MANAGER @ 0xB71F80: [u8; 0x964] = [0; 0x964];
    /// `CWanted::MaximumWantedLevel`
    pub static MAXIMUM_WANTED_LEVEL @ 0x8CDEE4: i32 = 6;
    /// `CWanted::MaximumChaosLevel`
    pub static MAXIMUM_CHAOS_LEVEL @ 0x8CDEE8: i32 = 0x23F0;
    /// `CGrassRenderer::m_farDist`
    pub static FAR_DIST @ 0x8D132C: f32 = 10.0;
    /// `CCheat::m_aCheatFunctions`: the cheats' functions (null where a cheat only toggles its flag)
    pub static CHEAT_FUNCTIONS @ 0x8A5B58: [u32; NUM_CHEATS] = [
        0x4385B0, 0x438890, 0x438B30, 0x438E40, 0x438E90, 0x438F20, 0x438F40, 0x438F50,
        0x438F60, 0x438F70, 0x438F80, 0, 0x438F90, 0x438FC0, 0x439B20, 0x439C70,
        0, 0x43A4A0, 0x43A4B0, 0x43A4C0, 0x43A4D0, 0x43A4E0, 0x43A4F0, 0x43A500,
        0x43A510, 0x43A520, 0x439D80, 0, 0, 0x438FF0, 0, 0,
        0x4390D0, 0x4390F0, 0, 0, 0x439110, 0x439150, 0x439190, 0x4391D0,
        0x439DD0, 0x439230, 0x439360, 0x4393D0, 0x439E50, 0x4393F0, 0x4394B0, 0x4394E0,
        0, 0, 0x43A530, 0x43A540, 0, 0, 0, 0x439510,
        0x439540, 0x439570, 0x439590, 0x4395A0, 0, 0, 0, 0x4395B0,
        0x439600, 0x4396C0, 0x4396F0, 0, 0, 0x439710, 0x439720, 0x439880,
        0, 0x4398D0, 0, 0x439F60, 0, 0, 0, 0,
        0, 0x439930, 0x439940, 0x4399D0, 0x43A550, 0x43A560, 0x43A570, 0x43A660,
        0x43A670, 0x43A680, 0, 0,
    ];
    /// `CCheat::m_aCheatsActive`
    pub static CHEATS_ACTIVE @ 0x969130: [u8; NUM_CHEATS] = [0; NUM_CHEATS];
    /// `CCheat::m_bHasPlayerCheated`
    pub static HAS_PLAYER_CHEATED @ 0x96918C: u8 = 0;
    /// `CEntryExitManager::ms_entryExitStackPosn`
    pub static ENTRY_EXIT_STACK_POSN @ 0x96A7C4: i32 = 0;
    /// `CEntryExitManager::ms_exitEnterState`
    pub static EXIT_ENTER_STATE @ 0x96A7CC: i32 = 0;
    /// `CEntryExitManager::mp_QuadTree`
    pub static ENTRY_EXIT_QUAD_TREE @ 0x96A7D0: GPtr<u8> = GPtr::NULL;
    /// `CEntryExitManager::mp_poolEntryExits`
    pub static POOL_ENTRY_EXITS @ 0x96A7D8: GPtr<u8> = GPtr::NULL;
    /// `CGangWars::bGangWarsActive`
    pub static GANG_WARS_ACTIVE @ 0x96AB90: u8 = 0;
    /// `CGangWars::bTrainingMission`
    pub static TRAINING_MISSION @ 0x96AB91: u8 = 0;
    /// `CReplay::Mode`: record or playback
    pub static REPLAY_MODE @ 0xA43088: u8 = 0;
    /// `CutsceneMgr::ms_running`
    pub static CUTSCENE_RUNNING @ 0xB5F851: u8 = 0;
    /// `CutsceneMgr::ms_cutsceneProcessing`
    pub static CUTSCENE_PROCESSING @ 0xB5F852: u8 = 0;
    /// `CAEAudioHardware::AEAudioHardware`
    pub static AUDIO_HARDWARE @ 0xB5F8B8: [u8; 0x1014] = [0; 0x1014];
    /// `TheCamera.m_pRwCamera`
    pub static THE_CAMERA_RW @ 0xB6F97C: GPtr<u8> = GPtr::NULL;
    /// `TheCamera.GetPosition()` (x, y, z at 0xB6F9CC)
    pub static CAMERA_POSITION @ 0xB6F9CC: [f32; 3] = [0.0; 3];
    /// `Clock::ms_nLastClockTick`
    pub static LAST_TICK @ 0xB70158: u32 = 0;
    /// `Clock::ms_nMillisecondsPerGameMinute`
    pub static MS_PER_MINUTE @ 0xB7015C: u32 = 0;
    /// `CPad::bInvertLook4Pad`
    pub static INVERT_LOOK_4_PAD @ 0xB73402: u8 = 0;
    /// `CTimeCycle::m_ExtraColourInter`
    pub static EXTRA_COLOUR_INTER @ 0xB79E3C: u32 = 0;
    /// `CTimeCycle::m_ExtraColourWeatherType`
    pub static EXTRA_COLOUR_WEATHER_TYPE @ 0xB79E40: i32 = 0;
    /// `CTimeCycle::m_ExtraColour`
    pub static EXTRA_COLOUR @ 0xB79E44: i32 = 0;
    /// `CTimeCycle::m_CurrentStoredValue` (the sun-vector / shadow ring index)
    pub static CURRENT_STORED_VALUE @ 0xB79FD0: u32 = 0;
    /// `CTimeCycle::m_bExtraColourOn`
    pub static EXTRA_COLOUR_ON @ 0xB7C484: u32 = 0;
    /// `CWorld::PlayerInFocus`
    pub static PLAYER_IN_FOCUS @ 0xB7CD74: u8 = 0;
    /// `CLocalisation::nastyGame`
    pub static NASTY_GAME @ 0xB9B7EC: u8 = 0;
    /// `CLocalisation::germanGame`
    pub static GERMAN_GAME @ 0xB9B7ED: u8 = 0;
    /// `CLocalisation::frenchGame`
    pub static FRENCH_GAME @ 0xB9B7EE: u8 = 0;
    /// `BreakablePlugin` offset in RpGeometry (`g_BreakablePlugin`, .bss)
    pub static BREAKABLE_OFFSET @ 0xBB4238: i32 = 0;
    /// `CProcObjectMan::g_procObjMan`
    pub static PROC_OBJ_MAN @ 0xBB7CB0: i32 = 0;
    /// `CCustomCarEnvMapPipeline::fakeEnvMapPipeMatData` (0xC bytes, .bss): two scale pairs (bytes),
    /// shininess byte, pad, `renderFrameCounter` word, texture
    pub static FAKE_ENV_MAP_MAT_DATA @ 0xC02D18: [u8; 0xC] = [0; 0xC];
    /// `CCustomCarEnvMapPipeline::m_gEnvMapPipeMatDataPool` (CPool*, entries 0xC)
    pub static ENV_MAT_POOL @ 0xC02D28: GPtr<u8> = GPtr::NULL;
    /// `CGrassRenderer::m_closeDist`
    pub static CLOSE_DIST @ 0xC02DBC: f32 = 0.0;
    /// `CPlantMgr::m_UnusedLocTriListHead`, `g_surfaceInfos`, `g_procObjMan`.
    pub static UNUSED_LOC_TRI_HEAD @ 0xC03984: u8 = 0;
    /// `CPlantMgr::m_UnusedColEntListHead`
    pub static UNUSED_HEAD @ 0xC03998: u32 = 0;
    /// `CPlantMgr::m_CloseColEntListHead` / `m_UnusedColEntListHead`.
    pub static CLOSE_HEAD @ 0xC0399C: GPtr<u8> = GPtr::NULL;
    /// `CPlantMgr::grassTexturesPtr`
    pub static GRASS_TEXTURES_PTR @ 0xC039E0: GPtr<u8> = GPtr::NULL;
    /// `g_boneNodeMan`
    pub static G_BONE_NODE_MAN @ 0xC10820: [u8; 0x4C0C] = [0; 0x4C0C];
    /// `g_ikChainMan`
    pub static G_IK_CHAIN_MAN @ 0xC15448: [u8; 0xB18] = [0; 0xB18];
    /// The function-static `CMatrix` of `ScanToGrabSectorList` and its init guard (bit 0); its `atexit`
    /// destructor is 0x8569A0.
    pub static EDGE_MATRIX @ 0xC195E8: [u32; 18] = [0; 18];
    /// `TheText`, the object `CText::Get` takes as `this` (its view is sa-hud's)
    pub static THE_TEXT @ 0xC1B340: [u8; 4] = [0; 4];
    /// `CHeli::NumberOfSearchLights`
    pub static NUMBER_OF_SEARCH_LIGHTS @ 0xC1C96C: u32 = 0;
    /// `g_waterCreatureMan` (`WaterCreatureManager_c` is sa-render's)
    pub static WATER_CREATURE_MANAGER @ 0xC1DF30: [u8; 4] = [0; 4];
    /// `CWaterLevel::m_nWaterConfiguration`
    pub static WATER_CONFIGURATION @ 0xC228A0: u32 = 0;
    /// `CPlantSurfPropMgr::m_countSurfPropsAllocated`
    pub static SURF_PROPS_ALLOCATED @ 0xC39ED4: u32 = 0;
    /// `CustomRoadsignMgr::pCharsetTex`
    pub static CHARSET_TEX @ 0xC3EF84: GPtr<u8> = GPtr::NULL;
    /// `CCustomRoadsignMgr::pCharsetLockedRaster` (0xC3EF88)
    pub static CHARSET_PIXELS @ 0xC3EF88: u32 = 0;
    /// `CPointLights::NumLights`
    pub static NUM_LIGHTS @ 0xC3F0D0: i32 = 0;
    /// `CBirds::bHasBirdBeenShot`
    pub static HAS_BIRD_BEEN_SHOT @ 0xC6A8A0: u8 = 0;
    /// `CBirds::uiNumberOfBirds`
    pub static NUM_BIRDS @ 0xC6A8A4: i32 = 0;
    /// `CCredits::bCreditsGoing`
    pub static CREDITS_ON @ 0xC6E97C: u8 = 0;
    /// `CMirrors::TypeOfMirror`
    pub static M_TYPE @ 0xC7C724: u32 = 0;
    /// `CMirrors::bRenderingReflection`
    pub static RENDERING_REFLECTION @ 0xC7C728: u8 = 0;
    /// `CWeather::InterpolationValue`
    pub static INTERPOLATION_VALUE @ 0xC8130C: f32 = 0.0;
    /// `CWeather::WeatherTypeInList`
    pub static WEATHER_TYPE_IN_LIST @ 0xC81310: i32 = 0;
    /// `CWeather::ForcedWeatherType` (i16)
    pub static FORCED_WEATHER_TYPE @ 0xC81318: i16 = 0;
    /// `CWeather::NewWeatherType`
    pub static NEW_WEATHER_TYPE @ 0xC8131C: i16 = 0;
    /// `CWeather::OldWeatherType`
    pub static OLD_WEATHER_TYPE @ 0xC81320: i16 = 0;
    /// `CWeather::Rain`
    pub static RAIN @ 0xC81324: f32 = 0.0;
    /// `CWeather::UnderWaterness`.
    pub static UNDER_WATERNESS @ 0xC8132C: f32 = 0.0;
    /// `CWindModifiers::Number` (0xC81450) and `Array[16]` (0x14 each: position, +0xC and +0x10 the two other
    /// arguments) at 0xC81458; `TheCamera`'s matrix pointer 0xB6F03C and placement position 0xB6F02C.
    pub static WIND_NUMBER @ 0xC81450: i32 = 0;
    /// `CGamma::ms_SavedGamma`: the ramp the game found, restored when it shuts down or loses the focus
    pub static SAVED_GAMMA @ 0xC8D4C8: [u16; 0x300] = [0; 0x300];
    /// `CGamma::ms_GammaTable`
    pub static GAMMA_TABLE @ 0xC8DAC8: u16 = 0;
    /// `PC_Scratch` / `s_MemoryHeapBuffer` (LoadLine(buffer) output)
    pub static PC_SCRATCH @ 0xC8E0C8: [u8; 0x4000] = [0; 0x4000];
    /// `Crwcore::_RwD3DDevice`
    pub static RW_D3D9_DEVICE @ 0xC97C28: GPtr<u8> = GPtr::NULL;
    /// `CClock::ms_nGameClockMonth`
    pub static MONTH @ 0xB70155: u8 = 0;
    /// `CClock::ms_nGameClockDays`
    pub static DAY @ 0xB70154: u8 = 0;
    /// `CClock::CurrentDay`
    pub static WEEKDAY @ 0xB7014E: u8 = 0;
    /// `CClock::ms_Stored_nGameClockMonths`
    pub static STORED_CLOCK_MONTHS @ 0xB7014D: u8 = 0;
    /// `CClock::ms_Stored_nGameClockDays`
    pub static STORED_CLOCK_DAYS @ 0xB7014C: u8 = 0;
    /// `CClock::ms_Stored_nGameClockHours`
    pub static STORED_CLOCK_HOURS @ 0xB7014B: u8 = 0;
    /// `CClock::ms_Stored_nGameClockMinutes`
    pub static STORED_CLOCK_MINUTES @ 0xB7014A: u8 = 0;
    pub static STR_SECTION_DELIMS @ 0x85A510: u8 = 32;
    /// `CModelInfo::ms_lastPositionSearched`
    pub static LAST_POSITION_SEARCHED @ 0xAAE948: i32 = 0;
    /// `CAnimManager::ms_aAnimBlocks`, 180 `CAnimBlock`s (sa-anim's `anim_blocks()` is the typed view)
    pub static ANIM_BLOCK_TABLE @ 0xB5D4A0: [u32; 0x5A0] = [0; 0x5A0];
    /// `gString` (common.h)
    pub static G_STRING @ 0xB71670: [u8; 352] = [0; 352];
    /// `CWorld::ms_nCurrentScanCode`
    pub static CURRENT_SCAN_CODE @ 0xB7CD78: u16 = 0;
    /// `CMenuSystem::num_menus_in_use`
    pub static NUM_MENUS_IN_USE @ 0xBA82E3: u8 = 0;
    /// `CAnimManager::ms_numAnimAssocDefinitions`
    pub static NUM_ANIM_ASSOC_DEFINITIONS @ 0xB4EA28: i32 = 0;
    /// `bScriptDontDisplayRadar`
    pub static DONT_DISPLAY_RADAR @ 0xBAA3FB: u8 = 0;
    /// `ms_bFailed`
    pub static OCT_TREE_FAILED @ 0xBC12DC: u8 = 0;
    /// `ms_level`
    pub static OCT_TREE_LEVEL @ 0xBC12E0: i32 = 0;
    /// `RwEngineInstance` (`G`); `G + 8` is the render frame word.
    pub static RW_ENGINE_INSTANCE @ 0xC97B24: GPtr<u8> = GPtr::NULL;
}

sa_core::global_parts! {
    /// `FrontEndMenuManager.m_bWidescreenOn` (+0x4B).
    pub static MENU_WIDESCREEN @ 0xBA6793: u8 = in crate::input::FRONT_END_MENU_MANAGER;
    /// `TheCamera` +0x14: the entity whose matrix position they use when set
    pub static CAM_ENTITY @ 0xB6F03C: GPtr<u8> = in THE_CAMERA;
    /// `TheCamera.m_bWideScreenOn`
    pub static CAMERA_WIDE_SCREEN_ON @ 0xB6F065: u8 = in THE_CAMERA;
    /// `TheCamera` +0x4: the vector `FindPlayerCentreOfWorld` / `CPickup::IsVisible` fall back to
    pub static CAM_VECTOR @ 0xB6F02C: [f32; 3] = in THE_CAMERA;
}

crate::global_parts! {
    pub static CAM0_MODE @ 0xB6F1A8: u8 = in THE_CAMERA;
}
