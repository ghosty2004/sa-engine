//! Globals several modules of the crate use: one definition each (ADR-001).
use sa_core::mem::GPtr;

sa_core::globals! {
    list GLOBALS;
    /// `ms_lodDistScale`
    pub static LOD_DIST_SCALE @ 0x8CD800: u32 = 0x3F99999A;
    /// `m_f3rdPersonCHairMultY`
    pub static CHAIR_MULT_Y @ 0xB6EC10: f32 = 0.0;
    /// `m_f3rdPersonCHairMultX`
    pub static CHAIR_MULT_X @ 0xB6EC14: f32 = 0.0;
    /// `m_fMouseAccelHorzntl`
    pub static MOUSE_ACCEL_HORZNTL @ 0xB6EC1C: f32 = 0.0;
    /// `gbCineyCamProcessedOnFrame`
    pub static CINEY_CAM_FRAME @ 0xB6EC40: u32 = 0;
    pub static FMT_S_D @ 0x86A6AC: u8 = 37;
    pub static FLEE_PERIOD @ 0x86F678: u32 = 0x3E8;
    pub static WANDER_ARG @ 0x86FCB0: u32 = 0x3F000000;
    /// `gfLaRiotsLightMult` (initially 1.0)
    pub static LA_RIOTS_LIGHT_MULT @ 0x8CD060: f32 = 1.0;
    /// The wake lifetime (`.data` f32, 150.0 in the image).
    pub static WAKE_LIFETIME @ 0x8D3940: f32 = 150.0;
    pub static SPEED_FX_USER_FRAME @ 0x8D5109: u8 = 1;
    /// `ms_fExtinguisherAimAngle`
    pub static EXTINGUISHER_AIM_ANGLE @ 0x8D610C: f32 = -0.34906587;
    /// `CPedToPlayerConversations::m_pPed` (registered reference)
    pub static P2P_PED @ 0x9691C0: GPtr<u8> = GPtr::NULL;
    /// `TimeTillNextAttack`
    pub static TIME_TILL_NEXT_ATTACK @ 0x96AB48: f32 = 0.0;
    /// `WarFerocity`
    pub static GW_FEROCITY @ 0x96AB58: i32 = 0;
    /// `pZoneToFightOver`
    pub static GW_ZONE @ 0x96AB88: GPtr<u8> = GPtr::NULL;
    /// `gbModelViewer`
    pub static MODEL_VIEWER @ 0xBA6728: u8 = 0;
    /// `waterclear256Raster`, `texWaterclear256`, `seabd32Raster`, `texSeabd32`, `waterwakeRaster`,
    /// `texWaterwake`
    pub static WATERCLEAR256_RASTER @ 0xC228A8: u32 = 0;
    pub static FRAME_WAKE_GENERATING_BOATS @ 0xC27994: [GPtr<u8>; 4] = [GPtr::NULL; 4];
    /// `CDraw::ms_fFarClipZ`.
    pub static FAR_CLIP_Z @ 0xC3EF9C: f32 = 0.0;
    pub static NEAR_CLIP_Z @ 0xC3EFA0: f32 = 0.0;
    /// `CPlayerSkin::m_txdSlot`
    pub static SKIN_TXD_SLOT @ 0xC3F03C: i32 = 0;
    pub static BLOOD_POOL_TEX @ 0xC40400: u32 = 0;
    pub static TEMP_INDICES_STORED @ 0xC4B954: u32 = 0;
    pub static DRUNKNESS @ 0xC73C58: u32 = 0;
    pub static TRAFFIC_LIGHTS_BRIGHTNESS @ 0xC812A8: f32 = 0.0;
    pub static WEATHER_WATER_DEPTH @ 0xC81330: f32 = 0.0;
    /// `CWeapon::ms_bTakePhoto`
    pub static TAKE_PHOTO @ 0xC8A7C1: u8 = 0;
    /// the three cross-hair textures (`RwTexture*`): 0xC8A810, 0xC8A814, 0xC8A818
    pub static TEXTURES @ 0xC8A810: [GPtr<u8>; 3] = [GPtr::NULL; 3];
    /// `CCoronas::MoonSize` (int32, converted as unsigned).
    pub static MOON_SIZE @ 0x8D4B60: u32 = 3;
}

sa_core::global_parts! {
    pub static SYS_DUST @ 0xA9AE18: GPtr<u8> = in sa_core::gameinit::FX;
    /// `TheCamera.m_placement.m_fHeading`.
    pub static CAM_HEADING @ 0xB6F038: f32 = in sa_core::shared_globals::THE_CAMERA;
    /// `TheCamera.m_mCameraMatrix` forward x / y (TheCamera +0xDC / +0xE0).
    pub static CAM_FORWARD_X @ 0xB6F104: f32 = in sa_core::shared_globals::THE_CAMERA;
    pub static CAM_FORWARD_Y @ 0xB6F108: f32 = in sa_core::shared_globals::THE_CAMERA;
    /// `TheCamera.m_fOrientation` (TheCamera +0x150).
    pub static CAM_ORIENTATION @ 0xB6F178: f32 = in sa_core::shared_globals::THE_CAMERA;
}
