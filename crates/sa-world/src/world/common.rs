//! Helpers shared by the PORT-WORLD modules (zones, pickups, garages, ...): raw field access at byte
//! offsets, x87 shorthands and the `orig!` declarations several modules call.

use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_math::x87::X87;

/// Raw field and global access (ADR-003 §3.2: one definition, in sa-core).
pub use sa_core::field::{at, g, rd, wr};
pub use sa_math::fpu::x;
pub use sa_math::fpu::xi;
pub use sa_math::fpu::ftol32;
/// The f32 a `fstp dword` stores.
#[inline]
pub fn f32_of(v: X87) -> f32 {
    v.to_f32()
}

sa_core::globals! {
    list GLOBALS;
    // foreign (owner: CCamera / CWorld), declared here so the hosted L1 specs can set them
    /// `TheCamera` +0x4: the vector `FindPlayerCentreOfWorld` / `CPickup::IsVisible` fall back to
    pub static CAM_VECTOR @ 0xB6F02C: [f32; 3] = [0.0; 3];
    /// `TheCamera` +0x14: the entity whose matrix position they use when set
    pub static CAM_ENTITY @ 0xB6F03C: GPtr<u8> = GPtr::NULL;
    /// `CWeather::WeatherRegion`, which `CWanted::Update` reads too
    pub static WEATHER_REGION @ 0xC81314: i16 = 0;
    /// `TheCamera`, the object the camera methods take as `this`: its address, with the fields sa-world reads
    /// declared one by one (the camera's view is sa-cam's)
    pub static THE_CAMERA @ 0xB6F028: [u8; 4] = [0; 4];
    /// `AudioEngine`, the object the audio engine's methods take as `this` (its view is sa-audio's)
    pub static AUDIO_ENGINE @ 0xB6BC90: [u8; 4] = [0; 4];
    pub static CAMERA_GARAGE_WE_ARE_IN @ 0xB6F844: GPtr<u8> = GPtr::NULL;
    pub static CAMERA_GARAGE_WE_ARE_IN_FOR_FIRST_PERSON @ 0xB6F848: GPtr<u8> = GPtr::NULL;
    pub static CAMERA_WIDE_SCREEN_ON @ 0xB6F065: u8 = 0;
    pub static CAMERA_MIRROR_ACTIVE @ 0xB6F998: u8 = 0;
    pub static CAMERA_VIEW_MATRIX @ 0xB6FA74: [u8; 0x48] = [0; 0x48];
    pub static CAMERA_MIRROR_VIEW_MATRIX @ 0xB6FABC: [u8; 0x48] = [0; 0x48];
    /// `TheText`, the object `CText::Get` takes as `this` (its view is sa-hud's)
    pub static THE_TEXT @ 0xC1B340: [u8; 4] = [0; 4];
    /// `CTheScripts::ScriptsForBrains` (`CScriptsForBrains` is sa-script's; its 0x14-byte entries start with the
    /// streamed script index)
    pub static SCRIPTS_FOR_BRAINS @ 0xA90CF0: [u8; 4] = [0; 4];
    /// `ClumpOffset`: the anim blend plugin's offset in an `RpClump` (sa-anim's)
    pub static ANIM_BLEND_CLUMP_OFFSET @ 0xB5F878: u32 = 0;
    /// `g_waterCreatureMan` (`WaterCreatureManager_c` is sa-render's)
    pub static WATER_CREATURE_MANAGER @ 0xC1DF30: [u8; 4] = [0; 4];
    /// `g_fx.m_SmokeHuge` (`Fx_c` is sa-render's)
    pub static FX_SMOKE_HUGE @ 0xA9AE20: GPtr<u8> = GPtr::NULL;
}

/// An entity's position as the original reads it inline: `m_matrix ? &m_matrix->pos : &m_placement.pos`
/// (+0x14 matrix, its +0x30; else +0x4).
#[inline]
/// The ped's `CTaskManager`, inside its intelligence.
pub fn task_manager(ped: crate::views::Ped) -> GPtr<u8> {
    ped.intelligence().read().byte_add(4)
}

/// [`task_manager`] of a ped given by address.
pub fn task_manager_at(ped: GPtr<u8>) -> GPtr<u8> {
    task_manager(crate::views::Ped::from(ped))
}

pub fn entity_pos(e: GPtr<u8>) -> GPtr<u8> {
    sa_core::views::Placeable::from(e).position().ptr()
}

/// [`entity_pos`] as a pointer to the three f32.
#[inline]
pub fn entity_pos_f(e: GPtr<u8>) -> GPtr<f32> {
    entity_pos(e).cast()
}

/// [`entity_pos`] as a pointer to the three dwords (bit copies).
#[inline]
pub fn entity_pos_u(e: GPtr<u8>) -> GPtr<u32> {
    entity_pos(e).cast()
}

/// The entity's position vector, read (three f32).
pub fn entity_pos3(e: GPtr<u8>) -> [f32; 3] {
    sa_core::field::rd3f(entity_pos(e))
}

/// `&ped->m_aWeapons[(int8)ped->m_nActiveWeaponSlot]` (the weapons at +0x5A0, stride 0x1C; the slot byte +0x718).
pub fn ped_active_weapon(p: GPtr<u8>) -> GPtr<u8> {
    p.byte_add(0x5A0 + rd::<i8>(p, 0x718) as isize * 0x1C)
}

/// The entity status of a wrecked vehicle.
pub const STATUS_WRECKED: u8 = 5;

/// `CEntity::m_nType` (the low 3 bits of +0x36).
pub fn entity_type(e: GPtr<u8>) -> u8 {
    rd::<u8>(e, 0x36) & 7
}

/// The camera position the original reads: `[0xB6F03C] + 0x30` when set, else the vector at 0xB6F02C.
pub fn cam_pos() -> GPtr<f32> {
    let e = CAM_ENTITY.get();
    if e.is_null() { CAM_VECTOR.ptr().cast() } else { e.byte_add(0x30).cast() }
}

/// `CPlaceable::GetHeading()` as the bytes inline it: `atan2(-fwd.x, fwd.y)` of the matrix (+0x14; FPATAN, the
/// raw register value) or the placement heading (+0x10) without one.
pub fn placeable_heading(e: GPtr<u8>) -> X87 {
    let m = rd::<GPtr<u8>>(e, 0x14);
    if m.is_null() {
        x(rd::<f32>(e, 0x10))
    } else {
        x(rd::<f32>(m, 0x10)).fchs().fpatan(x(rd::<f32>(m, 0x14)))
    }
}

pub use sa_core::bindings::load_data_from_work_buffer;
pub use sa_core::bindings::save_data_to_work_buffer;
pub use sa_core::bindings::find_player_coors;
pub use sa_core::bindings::find_player_ped;
pub use sa_core::bindings::find_player_vehicle;

/// The ped, vehicle and object pools as views of their objects (each call reads the `CPools` pointer once).
pub fn ped_pool() -> sa_core::pool::Pool<crate::views::Ped, { sa_core::layouts::size::CCopPed }> {
    sa_core::pool::Pool::at(sa_core::pool::PED_POOL.get())
}

pub fn vehicle_pool() -> sa_core::pool::Pool<crate::views::Vehicle, { sa_core::layouts::size::CHeli }> {
    sa_core::pool::Pool::at(sa_core::pool::VEHICLE_POOL.get())
}

pub fn object_pool() -> sa_core::pool::Pool<crate::views::Object, { sa_core::layouts::size::CCutsceneObject }> {
    sa_core::pool::Pool::at(sa_core::pool::OBJECT_POOL.get())
}
