//! Addresses (1.0 US) and field offsets of the engine state this layer reads and writes: the ones the ports use
//! (they keep the original layouts); names follow gta-reversed.

use crate::view::Pool;

/// `gGameState`.
pub const GAME_STATE: u32 = 0xC8D4C0;
/// `CTimer::ms_fTimeStep`.
pub const TIME_STEP: u32 = 0xB7CB5C;
/// `CTimer::ms_fTimeStepNonClipped`.
pub const TIME_STEP_NON_CLIPPED: u32 = 0xB7CB58;
/// `CTimer::m_snTimeInMilliseconds`.
pub const TIME_IN_MS: u32 = 0xB7CB84;
/// `RsGlobal.quit` (`RsGlobal` 0xC17040 + 0x10).
pub const RS_QUIT: u32 = 0xC17050;
/// `RsGlobal.frameLimit`: the frame rate the frame limiter caps at (30, set by `RsInitialize`).
pub const RS_FRAME_LIMIT: u32 = 0xC1704C;
/// `FrontEndMenuManager.m_bPrefsFrameLimiter` (`CMenuManager` 0xBA6748 + 0x4C): the menu's Frame Limiter (u8).
pub const MENU_PREFS_FRAME_LIMITER: u32 = 0xBA6794;
/// `RsGlobal.maximumWidth` / `maximumHeight`.
pub const RS_MAX_WIDTH: u32 = 0xC17044;
/// See [`RS_MAX_WIDTH`].
pub const RS_MAX_HEIGHT: u32 = 0xC17048;

/// `CTheScripts::ScriptSpace`: the main script as loaded; it starts with `GOTO` (opcode word, type byte, the
/// offset of the first chunk after the global variables), the variables follow.
pub const SCRIPT_SPACE: u32 = 0xA49960;
/// The size of [`SCRIPT_SPACE`] the main script is loaded into (`CTheScripts::Init` reads up to 0x30D40 bytes).
pub const MAIN_SCRIPT_MAX: u32 = 0x30D40;

/// `CWorld::Players` (`CPlayerInfo[2]`, 0x190 bytes each; `m_pPed` at +0, `m_nMoney` at +0xB8).
pub const PLAYERS: u32 = 0xB7CD98;
/// `sizeof(CPlayerInfo)`.
pub const PLAYER_INFO_SIZE: u32 = 0x190;
/// `CWorld::Players[0].m_nMoney`.
pub const PLAYER_MONEY: u32 = PLAYERS + 0xB8;
/// Number of `CWorld::Players` slots.
pub const PLAYER_SLOTS: u8 = 2;
/// `CWorld::PlayerInFocus` (u8).
pub const PLAYER_IN_FOCUS: u32 = 0xB7CD74;

/// `CPools::ms_pPedPool`, slot `sizeof(CCopPed)`.
pub const PED_POOL: Pool = Pool {
    global: 0xB74490,
    element: 0x7C4,
};
/// `CPools::ms_pVehiclePool`, slot `sizeof(CHeli)`.
pub const VEHICLE_POOL: Pool = Pool {
    global: 0xB74494,
    element: 0xA18,
};
/// `CPools::ms_pObjectPool`, slot `sizeof(CCutsceneObject)`.
pub const OBJECT_POOL: Pool = Pool {
    global: 0xB7449C,
    element: 0x19C,
};

/// `CVehicleModelInfo::ms_pInfoPool`, slot `sizeof(CVehicleStructure)`: one per loaded vehicle model.
pub const VEHICLE_STRUCTURE_POOL: Pool = Pool {
    global: 0xB4E680,
    element: 0x314,
};
/// `CEntryExitManager::mp_poolEntryExits`, slot `sizeof(CEntryExit)`.
pub const ENTRY_EXIT_POOL: Pool = Pool {
    global: 0x96A7D8,
    element: 0x3C,
};
/// `CEntryExit::m_nFlags` (u16; `ENABLE_ACCESS` 0x4000 lets peds use it).
pub const ENTRY_EXIT_FLAGS: u32 = 0x30;

/// The vehicle model ids (`MODEL_LANDSTAL` .. `MODEL_UTILTR1`).
pub const VEHICLE_MODELS: core::ops::RangeInclusive<i32> = 400..=611;

/// `CModelInfo::ms_modelInfoPtrs` (20,000 entries).
pub const MODEL_INFO_PTRS: u32 = 0xA9B0C8;
/// Entries of [`MODEL_INFO_PTRS`].
pub const MODEL_INFO_COUNT: u32 = 20_000;
/// `CPedModelInfo` vtable.
pub const VTBL_PED_MODEL_INFO: u32 = 0x85BDC0;
/// `CPlaceable` vtable (left in an entity after its destructor ran).
pub const VTBL_PLACEABLE: u32 = 0x863C40;

/// `CPad::NewKeyState` (i16 per game key).
pub const NEW_KEY_STATE: u32 = 0xB73190;
/// `CPad::Pads[0]`: `NewState` +0x0, `OldState` +0x30 (`CControllerState`, 0x30 bytes).
pub const PAD0: u32 = 0xB73458;
/// `CPad::NewMouseControllerState`: buttons +0x0..+0x6, `X` +0xC, `Y` +0x10.
pub const NEW_MOUSE: u32 = 0xB73418;

/// `CClock::ms_nGameClockHours` / `ms_nGameClockMinutes` (u8).
pub const CLOCK_HOURS: u32 = 0xB70153;
/// See [`CLOCK_HOURS`].
pub const CLOCK_MINUTES: u32 = 0xB70152;
/// `CWeather::ForcedWeatherType` / `NewWeatherType` / `OldWeatherType` (i16).
pub const WEATHER_FORCED: u32 = 0xC81318;
/// See [`WEATHER_FORCED`].
pub const WEATHER_NEW: u32 = 0xC8131C;
/// See [`WEATHER_FORCED`].
pub const WEATHER_OLD: u32 = 0xC81320;
/// `GAME_GRAVITY` (f32, `.rdata` in the original; the engine keeps it as data).
pub const GAME_GRAVITY: u32 = 0x863984;
/// `CGame::currArea` (i32).
pub const CURR_AREA: u32 = 0xB72914;

/// `FrontEndMenuManager.m_bMenuActive` (`FrontEndMenuManager` 0xBA6748 + 0x5C).
pub const MENU_ACTIVE: u32 = 0xBA67A4;
/// `FrontEndMenuManager.m_bHudOn`.
pub const MENU_HUD_ON: u32 = 0xBA6769;
/// `FrontEndMenuManager.m_nTargetBlipIndex` (+0x2C): the script handle of the blip the map's right click placed.
pub const MENU_TARGET_BLIP: u32 = 0xBA6774;
/// `CMenuManager::DrawBackground`'s background-sprite static (a byte; 0 on the map screen).
pub const MENU_BACKGROUND_SPRITE: u32 = 0xBA8298;
/// `CRadar::ms_RadarTrace` (175 `tRadarTrace` of 0x28 bytes).
pub const RADAR_TRACES: u32 = 0xBA86F0;
/// `CHud::bScriptDontDisplayRadar`.
pub const HUD_DONT_DISPLAY_RADAR: u32 = 0xBAA3FB;
/// `CStreaming::ms_aInfoForModel` (`CStreamingInfo`, 0x14 bytes each; `m_nLoadState` at +0x10).
pub const STREAMING_INFO: u32 = 0x8E4CC0;
/// `sizeof(CStreamingInfo)`.
pub const STREAMING_INFO_SIZE: u32 = 0x14;
/// Entries of `ms_aInfoForModel` (models, txds, collisions, ipls, ... up to the scripts).
pub const STREAMING_MODELS: u32 = 26_316;
/// `aWeaponInfo` (`CWeaponInfo`, 0x70 bytes; `m_nModelId1` at +0xC): types 0..47 at standard skill.
pub const WEAPON_INFO: u32 = 0xC8AAB8;
/// `sizeof(CWeaponInfo)`.
pub const WEAPON_INFO_SIZE: u32 = 0x70;
/// Weapon types with a standard-skill entry at their own index.
pub const WEAPON_INFO_STD_COUNT: u8 = 47;
/// `CAnimManager::ms_aAnimBlocks[180]` (`CAnimBlock`: `char szName[16]`, `bool bLoaded` +0x10, ... 0x20 bytes).
pub const ANIM_BLOCKS: u32 = 0xB5D4A0;
/// `sizeof(CAnimBlock)`.
pub const ANIM_BLOCK_SIZE: u32 = 0x20;
/// `CAnimManager::ms_numAnimBlocks`.
pub const ANIM_BLOCK_COUNT: u32 = 0xB4EA34;

/// `TheCamera` fields.
pub mod camera {
    /// `TheCamera.m_mCameraMatrix` (`CMatrix`; position at 0xB6F9CC).
    pub const MATRIX: u32 = 0xB6F99C;
    /// `TheCamera.Cams[0].Front`.
    pub const FRONT: u32 = 0xB6F32C;
    /// `TheCamera.Cams[0].Source`.
    pub const SOURCE: u32 = 0xB6F338;
    /// `TheCamera.Cams[0].Mode` (u16).
    pub const MODE: u32 = 0xB6F1A8;
    /// `TheCamera.Cams[0].FOV`.
    pub const FOV: u32 = 0xB6F250;
    /// `TheCamera.Cams[0].LookingLeft` / `LookingRight` (bool).
    pub const LOOKING_LEFT: u32 = 0xB6F1A4;
    /// See [`LOOKING_LEFT`].
    pub const LOOKING_RIGHT: u32 = 0xB6F1A5;
    /// `TheCamera.m_PlayerWeaponMode.m_nMode` (u16).
    pub const WEAPON_MODE: u32 = 0xB6F858;
    /// `CDraw::ms_fAspectRatio`.
    pub const ASPECT_RATIO: u32 = 0xC3EFA4;
}

/// `CPickups::aPickUps` (`CPickup[620]`, 0x20 bytes each).
pub const PICKUPS: u32 = 0x9788C0;
/// Entries of [`PICKUPS`].
pub const PICKUP_COUNT: u32 = 620;
/// `sizeof(CPickup)`.
pub const PICKUP_SIZE: u32 = 0x20;
/// The height difference below which `CPickup::Update` picks a pickup up (`.rdata` float).
pub const PICKUP_HEIGHT_RANGE: u32 = 0x858CA0;
/// The squared distance across below which `CPickup::Update` picks a pickup up (`.rdata` float).
pub const PICKUP_RANGE_SQUARED: u32 = 0x859BB4;

/// `CRestart::NumberOfHospitalRestarts` (u16).
pub const HOSPITAL_RESTART_COUNT: u32 = 0xA4326C;
/// Entries of `CRestart`'s restart point arrays (`MAX_RESTART_POINTS`).
pub const RESTART_POINTS: usize = 10;

/// `CMatrix` rows.
pub mod matrix {
    /// Right vector.
    pub const RIGHT: u32 = 0x00;
    /// Forward vector.
    pub const FORWARD: u32 = 0x10;
    /// Up vector.
    pub const UP: u32 = 0x20;
    /// Position.
    pub const POS: u32 = 0x30;
}

/// Field offsets of `CPlaceable` / `CEntity` / `CPhysical` / `CPed` / `CVehicle`.
pub mod off {
    /// vtable.
    pub const VTABLE: u32 = 0x0;
    /// `CPhysical::m_nPhysicalFlags` (u32 bit field).
    pub const PHYSICAL_FLAGS: u32 = 0x40;
    /// `CPickup::m_pObject`.
    pub const PICKUP_OBJECT: u32 = 0x4;
    /// `CPickup::m_nReferenceIndex` (the high word of the pickup's handle).
    pub const PICKUP_REFERENCE: u32 = 0x1A;
    /// `CPickup::m_nPickupType` (0: the slot is free).
    pub const PICKUP_TYPE: u32 = 0x1C;
    /// `CPickup::m_nFlags`.
    pub const PICKUP_FLAGS: u32 = 0x1D;
    /// `CObject::m_nObjectFlags`.
    pub const OBJECT_FLAGS: u32 = 0x140;
    /// `CPlaceable::m_placement.m_vPosn` (used when `m_matrix` is null).
    pub const PLACEMENT_POS: u32 = 0x4;
    /// `CPlaceable::m_placement.m_fHeading`.
    pub const PLACEMENT_HEADING: u32 = 0x10;
    /// `CPlaceable::m_matrix` (`CMatrixLink*`).
    pub const MATRIX: u32 = 0x14;
    /// `CEntity::m_pRwObject`.
    pub const RW_OBJECT: u32 = 0x18;
    /// `CEntity::m_nModelIndex` (u16).
    pub const MODEL: u32 = 0x22;
    /// `CEntity::m_AreaCode` (u8).
    pub const AREA: u32 = 0x2F;
    /// `CPhysical::m_vecMoveSpeed`.
    pub const MOVE_SPEED: u32 = 0x44;
    /// `CPhysical::m_vecTurnSpeed`.
    pub const TURN_SPEED: u32 = 0x50;
    /// `CPhysical::m_pMovingList` (non-zero while the entity is in the world's moving list).
    pub const MOVING_LIST: u32 = 0xB4;

    /// `CPed` flag dwords.
    pub const PED_FLAGS: u32 = 0x46C;
    /// `bInVehicle` in the first flag dword.
    pub const PED_IN_VEHICLE: u32 = 1 << 8;
    /// `CPed::m_nPedState`.
    pub const PED_STATE: u32 = 0x530;
    /// `CPed::m_fHealth`.
    pub const PED_HEALTH: u32 = 0x540;
    /// `CPed::m_fArmour`.
    pub const PED_ARMOUR: u32 = 0x548;
    /// `CPed::m_fCurrentRotation`.
    pub const PED_HEADING: u32 = 0x558;
    /// `CPed::m_fAimingRotation`.
    pub const PED_HEADING_GOAL: u32 = 0x55C;
    /// `CPed::m_pVehicle`.
    pub const PED_VEHICLE: u32 = 0x58C;
    /// `CPed::m_aWeapons` (13 `CWeapon`s of 0x1C bytes: type +0x0, state +0x4, ammo in clip +0x8, total +0xC).
    pub const PED_WEAPONS: u32 = 0x5A0;
    /// `sizeof(CWeapon)`.
    pub const WEAPON_SIZE: u32 = 0x1C;
    /// `CPed::m_nActiveWeaponSlot` (u8).
    pub const PED_WEAPON_SLOT: u32 = 0x718;
    /// `CPed::m_pPlayerData` (`CPlayerPedData*`, player peds only).
    pub const PED_PLAYER_DATA: u32 = 0x480;
    /// `CPlayerPedData::m_pWanted` (`CWanted*`).
    pub const PLAYER_DATA_WANTED: u32 = 0x0;
    /// `CPlayerPedData::m_fLookPitch`.
    pub const PLAYER_DATA_LOOK_PITCH: u32 = 0x54;
    /// `CWanted::m_WantedLevel`.
    pub const WANTED_LEVEL: u32 = 0x2C;

    /// `CVehicle::m_nVehicleFlags` byte with the siren bit (0x80).
    pub const VEH_SIREN_BYTE: u32 = 0x42D;
    /// `CVehicle::m_nPrimaryColor` / `m_nSecondaryColor`.
    pub const VEH_COLOURS: u32 = 0x434;
    /// `CVehicle::m_pDriver`.
    pub const VEH_DRIVER: u32 = 0x460;
    /// `CVehicle::m_apPassengers[8]`.
    pub const VEH_PASSENGERS: u32 = 0x464;
    /// `CVehicle::m_nMaxPassengers` (u8).
    pub const VEH_MAX_PASSENGERS: u32 = 0x488;
    /// `CVehicle::m_fHealth`.
    pub const VEH_HEALTH: u32 = 0x4C0;
    /// `CVehicle::m_pTractor` (the cab towing this trailer).
    pub const VEH_TRACTOR: u32 = 0x4C4;
    /// `CVehicle::m_pTrailer`.
    pub const VEH_TRAILER: u32 = 0x4C8;
    /// `CTrain::m_fTrainSpeed`.
    pub const TRAIN_SPEED: u32 = 0x5A4;
}

/// Vehicle class vtables.
pub const VEHICLE_VTABLES: [(u32, sa_types::vehicle::VehicleClass); 10] = {
    use sa_types::vehicle::VehicleClass as C;
    [
        (0x871120, C::Automobile),
        (0x871360, C::Bike),
        (0x871528, C::Bmx),
        (0x871680, C::Heli),
        (0x8717D8, C::MonsterTruck),
        (0x871948, C::Plane),
        (0x871AE8, C::QuadBike),
        (0x871C28, C::Trailer),
        (0x8721A0, C::Boat),
        (0x872370, C::Train),
    ]
};
