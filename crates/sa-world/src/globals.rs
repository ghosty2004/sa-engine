//! Globals several modules of the crate use: one definition each (ADR-001).
use sa_core::mem::GPtr;

sa_core::globals! {
    list GLOBALS;
    /// `bPlayerIsOffTheMap`
    pub static SCRIPTS_PLAYER_OFF_THE_MAP @ 0xA444A4: u8 = 0;
    /// `unk`
    pub static STATS_CURRENT_ID @ 0xB794CC: i16 = 0;
    /// `relVelCamCollisionVehiclesSqr`
    pub static REL_VEL_CAM_COLLISION_VEHICLES_SQR @ 0x8A5B18: f32 = 0.010000001;
    /// `gFramesToConsiderSittingOnStillTrue`
    pub static SITTING_FRAMES @ 0x8A5B1C: i32 = 30;
    /// `bLimitPlayerDistance`
    pub static LIMIT_PLAYER_DISTANCE @ 0x8A5E4A: u8 = 1;
    /// `MaxPlayerDistance`
    pub static MAX_PLAYER_DISTANCE @ 0x8A5E4C: f32 = 20.0;
    /// `CGameLogic::n2PlayerPedInFocus` (eFocusedPlayer, default NONE = 2)
    pub static TWO_PLAYER_PED_IN_FOCUS @ 0x8A5E50: i32 = 2;
    /// `bReplayEnabled`
    pub static REPLAY_ENABLED @ 0x8A6160: u8 = 1;
    /// `gCurCamColVars` (index of the active row of `gCamColVars`)
    pub static CUR_CAM_COL_VARS @ 0x8CCB80: u8 = 5;
    /// `bShowUpdateStats`
    pub static SHOW_UPDATE_STATS @ 0x8CDE56: u8 = 1;
    pub static SHELF_COUNTER @ 0x8D0948: i32 = 2;
    /// `CCustomBuildingDNPipeline::m_fDNBalanceParam`, the DN pipeline, the update slot and "update all".
    pub static DN_BALANCE @ 0x8D12C0: f32 = 1.0;
    /// `ms_fPedNominalRadius`
    pub static PED_NOMINAL_RADIUS @ 0x8D22B0: u32 = 0x3EB33333;
    /// `CPopulation::NumberOfPedsInUseInterior`
    pub static NUMBER_OF_PEDS_IN_USE_INTERIOR @ 0x8D253C: u32 = 40;
    pub static PLANE_GEN_ACTIVE @ 0x8D33BC: u8 = 1;
    /// `gpColCache`
    pub static COL_CACHE @ 0x9655CC: GPtr<u8> = GPtr::NULL;
    /// `gColCacheNumEntries`
    pub static COL_CACHE_COUNT @ 0x9655D8: i32 = 0;
    /// `gbTryDoubleSidedCollision`
    pub static CAST_BACKFACES @ 0x9655E4: u8 = 0;
    /// `gFramesSittingOnTimeOut`
    pub static SITTING_TIME_OUT @ 0x9689D4: i32 = 0;
    /// `gpLastSittingOnEntity`
    pub static LAST_SITTING_ON @ 0x9689D8: GPtr<u8> = GPtr::NULL;
    /// `CCarCtrl::CountDownToCarsAtStart`
    pub static COUNT_DOWN_TO_CARS_AT_START @ 0x9690C0: u8 = 0;
    /// `ms_spawnPoint`
    pub static SPAWN_POINT @ 0x96A7C0: GPtr<u8> = GPtr::NULL;
    /// `mp_Active`
    pub static MP_ACTIVE @ 0x96A7D4: u32 = 0;
    /// `f2PlayerStartHeading`
    pub static F2_PLAYER_START_HEADING @ 0x96A840: f32 = 0.0;
    /// `vec2PlayerStartLocation`
    pub static VEC2_PLAYER_START_LOCATION @ 0x96A9AC: f32 = 0.0;
    /// `CGangWars::TerritoryUnderControlPercentage`
    pub static TERRITORY_UNDER_CONTROL_PERCENTAGE @ 0x96AB9C: f32 = 0.0;
    /// `bDoLoadSceneWhenDone`
    pub static DO_LOAD_SCENE_WHEN_DONE @ 0x97FACC: u8 = 0;
    /// `FramesActiveLookAroundCam`
    pub static FRAMES_ACTIVE @ 0x97FAD0: u32 = 0;
    /// `bAllowLookAroundCam`
    pub static ALLOW_LOOK_AROUND @ 0x97FAE0: u8 = 0;
    /// `bPlayingBackFromFile`
    pub static REINIT_WHEN_DONE @ 0x97FAE1: u8 = 0;
    /// `pStoredCam`
    pub static STORED_CAM @ 0x97FAF8: GPtr<u32> = GPtr::NULL;
    /// `CameraFixed`
    pub static FIXED_Z @ 0x97FB24: f32 = 0.0;
    pub static FIXED_Y @ 0x97FB28: f32 = 0.0;
    pub static FIXED_X @ 0x97FB2C: f32 = 0.0;
    /// `Playback`
    pub static PLAYBACK @ 0x97FB64: u32 = 0;
    /// `Record`
    pub static REC_POS @ 0x97FB70: u32 = 0;
    pub static REC_BASE @ 0x97FB74: u32 = 0;
    /// `ms_bHasBought`
    pub static HAS_BOUGHT @ 0xA972A0: u8 = 0;
    /// `ms_priceSectionLoaded`
    pub static SECTION_LOADED @ 0xA9A7C8: i32 = 0;
    /// `ms_numPrices`
    pub static NUM_PRICES @ 0xA9A7CC: i32 = 0;
    /// `ms_numPriceModifiers`
    pub static NUM_PRICE_MODIFIERS @ 0xA9A7D0: i32 = 0;
    /// `ms_shopLoaded`
    pub static SHOP_LOADED_NAME @ 0xA9A7D8: u8 = 0;
    /// `CTagManager::ms_numTags`
    pub static NUM_TAGS @ 0xA9AD70: i32 = 0;
    /// `CTagManager::ms_numTagged`
    pub static NUM_TAGGED @ 0xA9AD74: i32 = 0;
    /// `gbFirstPersonRunThisFrame`
    pub static FIRST_PERSON_RUN @ 0xB6EC20: u8 = 0;
    /// `gLastRadiusUsedInCollisionPreventionOfCamera` (written by `CameraColDetAndReact`, read by
    /// `ImproveNearClip`)
    pub static LAST_RADIUS_USED_IN_COLLISION_PREVENTION @ 0xB6EC6C: f32 = 0.0;
    /// `gBuildings`
    pub static G_BUILDINGS @ 0xB71804: i32 = 0;
    /// `TotalNumStatMessages`
    pub static TOTAL_NUM_STAT_MESSAGES @ 0xB794D0: u32 = 0;
    /// `bStatUpdateMessageDisplayed`
    pub static STAT_UPDATE_MESSAGE_DISPLAYED @ 0xB794D4: u8 = 0;
    pub static SPRITE_BRIGHTNESS @ 0xB7C4E4: f32 = 0.0;
    pub static SHADOW_STRENGTH @ 0xB7C4E8: u32 = 0;
    /// `CTimeCycle::m_VectorToSun[16]`
    pub static VECTOR_TO_SUN @ 0xB7CA50: [f32; 48] = [0.0; 48];
    /// `bForceProcessControl`
    pub static FORCE_PROCESS_CONTROL @ 0xB7CD6E: u8 = 0;
    /// `m_Wants_To_Draw_Hud`
    pub static EDITOR_DEBUG_TEXT @ 0xBAA45D: u8 = 0;
    pub static BIG_MESSAGE_2 @ 0xBAADC0: u8 = 0;
    /// `g_currFurnitureId`
    pub static CURR_FURNITURE_ID @ 0xBAB378: u16 = 0;
    /// `g_currSubGroupId`
    pub static CURR_SUB_GROUP_ID @ 0xBAB37C: u16 = 0;
    /// `g_furnitureMan`
    pub static FURNITURE_MAN @ 0xBAB380: u8 = 0;
    pub static FREE_ITEMS @ 0xBAD3EC: u8 = 0;
    /// `CPopulation::m_CountDownToPedsAtStart`
    pub static COUNT_DOWN_TO_PEDS_AT_START @ 0xC0EC23: u8 = 0;
    /// `CWaterLevel::m_nWaterTimeOffset`
    pub static WATER_TIME_OFFSET @ 0xC228A4: u32 = 0;
    /// `gpCoronaTexture[10]` (RwTexture*)
    pub static CORONA_TEXTURES @ 0xC3E000: [GPtr<u8>; 10] = [GPtr::NULL; 10];
    /// `CPostEffects::m_bHeatHazeFX`
    pub static HEAT_HAZE_FX @ 0xC402BA: u8 = 0;
    pub static WATER_ENABLE @ 0xC402D3: u8 = 0;
    pub static SHADOW_PED_TEX @ 0xC403E4: u32 = 0;
    pub static TEX_HELI @ 0xC403E8: u32 = 0;
    /// `COcclusion::NumActiveOccluders`
    pub static NUM_ACTIVE_OCCLUDERS @ 0xC73CC0: i32 = 0;
    /// `CSpecialFX::bVideoCam`, `bLiftCam`, `bSnapShotActive`, `SnapShotFrames`.
    pub static VIDEO_CAM @ 0xC7C70C: u8 = 0;
    pub static LIFT_CAM @ 0xC7C70D: u8 = 0;
    pub static SUN_GLARE @ 0xC812E0: f32 = 0.0;
    /// `CWeather::Wind`
    pub static WIND @ 0xC812F0: f32 = 0.0;
    pub static WIND_DIR_Y @ 0xC813E4: f32 = 0.0;
}

sa_core::global_parts! {
    /// `MI_GRASSHOUSE` (int16 model index at 0x8CD6F4)
    pub static MI_GRASSHOUSE @ 0x8CD6F4: u16 = in sa_stream::modelinfo::model_indices::MODEL_INDICES_A;
    pub static SYS_SMOKE @ 0xA9AE24: GPtr<u8> = in sa_core::gameinit::FX;
    /// TheCamera +0xE4 / +0xE8 (distance to the nearest wavy water quad, that quad's z)
    pub static CAM_DIST_TO_WATER @ 0xB6F10C: f32 = in sa_core::shared_globals::THE_CAMERA;
}
