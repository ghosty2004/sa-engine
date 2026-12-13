//! Globals several modules of the crate use: one definition each (ADR-001).
use sa_core::mem::GPtr;

sa_core::globals! {
    list GLOBALS;
    /// `ms_colModelWeapon`
    pub static COL_MODEL_WEAPON @ 0x968FD0: u32 = 0;
    /// `ms_bRenderOutsideTunnels`
    pub static RENDERER_FLAG_B745C1 @ 0xB745C1: u8 = 0;
    /// `m_loadingPriority`
    pub static RENDERER_LOADING_PRIORITY @ 0xB76850: u8 = 0;
    pub static USE_NEWS_HELI @ 0xB7CB8C: u8 = 0;
    /// `CWorld::ms_aSectors` (120 x 120: buildings `CPtrListSingleLink`, dummies `CPtrListDoubleLink`)
    pub static SECTORS @ 0xB7D0B8: [[GPtr<u8>; 2]; 14400] = [[GPtr::NULL; 2]; 14400];
    /// `CWorld::ms_aLodPtrLists` (30 x 30 single-link lists)
    pub static LOD_PTR_LISTS @ 0xB99EB8: [GPtr<u8>; 900] = [GPtr::NULL; 900];
    /// `CPopCycle::m_pCurrZoneInfo` (`CZoneInfo*`)
    pub static CURR_ZONE_INFO @ 0xC0BC68: GPtr<u8> = GPtr::NULL;
    /// `m_LoadedBoats` (0xC0E998), `m_InAppropriateLoadedCars` (0xC0E9C8), `m_AppropriateLoadedCars`
    /// (0xC0E9F8) and the 11 `m_LoadedGangCars` (0xC0EA28, stride 0x2E) up to `bZoneChangeHasHappened`
    pub static LOADED_CAR_GROUPS @ 0xC0E998: [u8; 0x28A] = [0; 0x28A];
    /// `CPopulation::m_nNumPedsInGroup` (57 used, 3 padding words up to `m_CarGroups`)
    pub static NUM_PEDS_IN_GROUP @ 0xC0ECC0: [u16; 60] = [0; 60];
    /// `CWeather::WeatherRegion`, which `CWanted::Update` reads too
    pub static WEATHER_REGION @ 0xC81314: i16 = 0;
}
