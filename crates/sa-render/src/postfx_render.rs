//! WRITER-RENDER-BIG-2: `CPostEffects::Render` (0x7046E0), the per-frame post-effect dispatcher. Ported
//! from the 1.0 US bytes; gta-reversed `PostEffects.cpp` as reading aid (several of its branches differ
//! from the bytes, noted below). x87 arithmetic follows the original's instruction order on the
//! `sa_math::x87::X87` model.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{ftol32, g, jne, jp, k, rd, x, xi};

use crate::bindings::rw_raster_push_context;
use crate::bindings::rw_raster_render_fast;
use sa_core::bindings::file_set_dir as set_dir;
use sa_core::bindings::link_list_clear;
use sa_core::bindings::render_weapon_peds_for_pc;
use sa_core::bindings::rw_camera_end_update;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::find_player_speed;
use sa_world::bindings::get_lighting_from_col;
use crate::bindings::rw_raster_pop_context;
use sa_core::bindings::file_set_dir_my_documents as set_dir_my_documents;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::rs_camera_begin_update;
use sa_core::bindings::timer_resume;
use sa_core::bindings::timer_suspend;
use crate::bindings::cam_no_rain;
use crate::bindings::player_no_rain;
use sa_core::bindings::fclose;
use sa_core::bindings::fopen;
use sa_core::shared_globals::CAM_ENTITY;
use sa_core::platform::RS_MAXIMUM_WIDTH;
use sa_core::platform::RS_MAXIMUM_HEIGHT;
use sa_pop::globals::LA_RIOTS_LIGHT_MULT;
pub use sa_pop::globals::SPEED_FX_USER_FRAME;
use crate::posteffects::IN_CUTSCENE;
use sa_world::globals::HEAT_HAZE_FX;
use crate::posteffects::DARKNESS_FILTER;
use crate::posteffects::CCTV;
use crate::posteffects::RAIN_ENABLE;
pub use sa_world::globals::WATER_ENABLE;
use crate::posteffects::RASTER_FRONT_BUFFER;
use sa_core::shared_globals::RAIN;
pub use sa_pop::globals::WEATHER_WATER_DEPTH;
use sa_pop::globals::TAKE_PHOTO;
orig! {
    /// `RwRenderStateSet(state, value)` (`RwGlobals` +0x20)
    fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xc97b24 0x20 => unported;
    /// `CPostEffects::Fog()` (0x704150)
    fn post_fog() = cdecl 0x704150 => crate::posteffects_filters::post_fog;
    /// `CPostEffects::ColourFilter(RwRGBA pass1, RwRGBA pass2)` (0x703650)
    fn colour_filter(pass1: u32, pass2: u32) = cdecl 0x703650 => crate::mvpd_r3::colour_filter;
    /// `CPostEffects::DarknessFilter(int alpha)` (0x702f00)
    fn darkness_filter(alpha: u32) = cdecl 0x702f00 => unported;
    /// `CPostEffects::Radiosity(int limit, int filterPasses, int renderPasses, int intensity)` (0x702080)
    fn radiosity(limit: u32, filter: u32, render: u32, intensity: u32) = cdecl 0x702080 => crate::postfx_radiosity::post_radiosity;
    /// `CPostEffects::SetSpeedFXManualSpeedCurrentFrame(float)` (0x700be0; the float as a raw dword)
    fn set_speed_fx_manual(v: u32) = cdecl 0x700be0 => unported;
    /// `CPostEffects::SpeedFX(float)` (0x7030a0; the float as a raw dword)
    fn speed_fx(v: u32) = cdecl 0x7030a0 => unported;
    /// `CPostEffects::NightVision(RwRGBA)` (0x7011c0)
    fn night_vision(col: u32) = cdecl 0x7011c0 => unported;
    /// `CPostEffects::Grain(int strength, bool)` (0x7037c0)
    fn grain(strength: u32, update: u32) = cdecl 0x7037c0 => crate::posteffects_filters::grain;
    /// `CPostEffects::InfraredVision(RwRGBA, RwRGBA)` (0x703f80)
    fn infrared_vision(c1: u32, c2: u32) = cdecl 0x703f80 => crate::posteffects_filters::infrared_vision;
    /// `CPostEffects::HeatHazeFX(float intensity, bool alwaysOn)` (0x701780; the float as a raw dword)
    fn heat_haze_fx(intensity: u32, always: u32) = cdecl 0x701780 => unported;
    /// `CPostEffects::UnderWaterRipple(RwRGBA, float xo, float yo, int strength, float speed, float freq)`
    /// (0x7039c0; floats as raw dwords)
    fn under_water_ripple(col: u32, xo: u32, yo: u32, strength: u32, speed: u32, freq: u32) = cdecl 0x7039c0 => unported;
    /// `CPostEffects::CCTV()` (0x702f40)
    fn cctv() = cdecl 0x702f40 => unported;
    /// CRT `sprintf(buf, fmt, int)` (0x821bb5)
    fn sprintf1(buf: GPtr<u8>, fmt: GPtr<u8>, v: u32) -> i32 = cdecl 0x821bb5 => unported;
    /// `JPegCompressScreenToFile(RwCamera*, const char*)` (0x5d0820)
    fn jpeg_compress_screen_to_file(cam: GPtr<u8>, name: GPtr<u8>) = cdecl 0x5d0820 => crate::jpeg_plugin::jpeg_compress_screen_to_file;
}

/// `CPostEffects` flags (bytes).
const DISABLE_ALL: usize = 0xc4_02cf;
const NIGHT_VISION: usize = 0xc4_02b8;
const INFRARED_VISION: usize = 0xc4_02b9;
const SPEED_FX: usize = 0x8d_5100;
/// `CTimeCycle::m_fPostFx1Red` .. `m_fPostFx2Alpha` (8 floats).
const POSTFX_COLOURS: usize = 0xb7_c518;
/// `CTimer::ms_fTimeStep`.
const TIME_STEP: usize = 0xb7_cb5c;
/// `CGame::currArea`.
const CURR_AREA: usize = 0xb7_2914;
/// `Scene.m_pRwCamera`, `CPostEffects::pRasterFrontBuffer`, `TheCamera.m_pRwCamera`.
const SCENE_CAMERA: usize = 0xc1_703c;
/// `gString`, `"Gallery\\gallery%d.jpg"`, `"rb"`, `""`, `CVisibilityPlugins::ms_weaponPedsForPC`.
const G_STRING: usize = 0xb7_1670;
const GALLERY_FMT: usize = 0x87_2644;
const EMPTY_STR: usize = 0x85_8b54;
const WEAPON_PEDS_FOR_PC: usize = 0xc8_8224;

use sa_core::field::gf;

use sa_core::field::gr8 as gb;

use sa_core::field::gr32 as gd;
use sa_core::rdata::MODE_READ;
use crate::clouds_render::UNDER_WATERNESS;
use crate::clouds_render::WATER_FX_START;
use crate::fx_emitter_render::HEAT_HAZE_ENABLED;
use crate::posteffects_filters::DARKNESS_ALPHA;
use crate::posteffects_filters::NIGHT_VISION_SWITCH_ON_FX_COUNT;
use crate::posteffects_filters::SPEED_FX_MANUAL;
use sa_anim::cutscene::CUTSCENE_RUNNING;
use sa_core::game::MENU_ACTIVATE_NEXT_FRAME;
use sa_core::timer::SNAPSHOT_ACTIVE;
use sa_world::world::common::CAM_VECTOR;
use sa_world::views::Vehicle;
use sa_core::view::View;
pub use sa_core::shared_globals::CUTSCENE_PROCESSING;
pub use sa_core::shared_globals::THE_CAMERA_RW;

sa_core::globals! {
    list GLOBALS;
    pub static SPEED_FX_USER @ 0x8D5108: u8 = 1;
    pub static FILTER_X_OFFSET @ 0x8D5130: f32 = 4.0;
    pub static FILTER_Y_OFFSET @ 0x8D5134: f32 = 24.0;
    pub static WATER_DEPTH_DARKNESS @ 0x8D5144: u8 = 1;
    pub static WATER_FULL_DARKNESS @ 0x8D5148: f32 = 90.0;
    pub static COLOR1_MULT @ 0x8D5160: f32 = 1.0;
    pub static COLOR2_MULT @ 0x8D5164: f32 = 1.0;
    pub static EXTRA_RATE @ 0x8D5168: f32 = 0.0005;
    /// `.data` floats: `SCREEN_EXTRA_MULT_BASE_CAP`, change rate, base mult, the two colour multipliers,
    /// `gfLaRiotsLightMult`.
    pub static EXTRA_CAP @ 0x8D516C: u32 = 0x3eb33333;
    pub static EXTRA_BASE_MULT @ 0x8D5170: f32 = 1.0;
    /// `.data` settings: `m_bColorEnable`, `m_bSpeedFX`, `m_bSpeedFXUserFlag`, `m_bSpeedFXUserFlagCurrentFrame`,
    /// `m_bWaterDepthDarkness`.
    pub static COLOR_ENABLE @ 0x8D518C: u8 = 1;
    pub static GRAIN_ENABLE @ 0xC402B4: u8 = 0;
    pub static FOG @ 0xC402C6: u8 = 0;
    pub static SPEED_FX_TEST_MODE @ 0xC402C7: u8 = 0;
    pub static RADIOSITY @ 0xC402CC: u8 = 0;
    pub static RADIOSITY_BYPASS @ 0xC402CE: u8 = 0;
    pub static SAVE_PHOTO_FROM_SCRIPT @ 0xC402D0: u8 = 0;
    pub static SAVE_TO_GALLERY @ 0xC40320: u8 = 0;
    pub static WAIT_FOR_ONE_FRAME @ 0xC40321: u8 = 0;
    pub static WATER_GREEN @ 0xC40324: f32 = 0.0;
    pub static CURRENT_STRENGTH @ 0xC40328: i32 = 0;
    /// `s_ExtraMult` and its guard; `s_CurrentStrength`, `s_WaterGreen`, `s_WaitForOneFrame`, `s_SavePhotoToGallery`.
    pub static EXTRA_MULT @ 0xC4032C: f32 = 0.0;
    pub static EXTRA_MULT_GUARD @ 0xC40330: u32 = 0;
    pub static SNAPSHOT_FRAMES @ 0xC7C710: u32 = 0;
    pub static WEATHER_HEAT_HAZE_CONTROL @ 0xC812D8: u32 = 0;
    pub static WEATHER_HEAT_HAZE @ 0xC812DC: f32 = 0.0;
    /// `m_grainStrength`
    pub(crate) static GRAIN_STRENGTH @ 0x8D5094: u32 = 64;
    /// `m_NightVisionGrainStrength`
    pub(crate) static NIGHT_VISION_GRAIN_STRENGTH @ 0x8D50A8: u32 = 48;
    /// `m_NightVisionMainCol`
    pub(crate) static NIGHT_VISION_MAIN_COL @ 0x8D50AC: u32 = 0xFF008200;
    /// `m_fNightVisionSwitchOnFXTime`
    pub(crate) static NIGHT_VISION_SWITCH_ON_FX_TIME @ 0x8D50B0: u32 = 0x42480000;
    /// `m_InfraredVisionGrainStrength`
    pub(crate) static INFRARED_VISION_GRAIN_STRENGTH @ 0x8D50B4: u32 = 64;
    /// `m_InfraredVisionCol`
    pub(crate) static INFRARED_VISION_COL @ 0x8D50CC: u32 = 0xFF3C286E;
    /// `m_InfraredVisionMainCol`
    pub(crate) static INFRARED_VISION_MAIN_COL @ 0x8D50D0: u32 = 0xFFC80064;
    /// `m_DarknessFilterRadiosityIntensityLimit`
    pub(crate) static DARKNESS_FILTER_RADIOSITY_INTENSITY_LIMIT @ 0x8D50F8: u32 = 45;
    /// `m_RadiosityRenderPasses`
    pub(crate) static RADIOSITY_RENDER_PASSES @ 0x8D510C: u32 = 2;
    /// `m_RadiosityFilterPasses`
    pub(crate) static RADIOSITY_FILTER_PASSES @ 0x8D5110: u32 = 1;
    /// `m_RadiosityIntensityLimit`
    pub(crate) static RADIOSITY_INTENSITY_LIMIT @ 0x8D5114: u32 = 220;
    /// `m_RadiosityIntensity`
    pub(crate) static RADIOSITY_INTENSITY @ 0x8D5118: u32 = 35;
    /// `m_waterStrength`
    pub(crate) static WATER_STRENGTH @ 0x8D512C: u32 = 64;
    /// `m_waterSpeed`
    pub(crate) static WATER_SPEED @ 0x8D5138: u32 = 0x3AC49BA6;
    /// `m_waterFreq`
    pub(crate) static WATER_FREQ @ 0x8D513C: u32 = 0x3D23D70A;
    /// `m_waterCol`
    pub(crate) static WATER_COL @ 0x8D5140: u32 = 0x40404040;
}

sa_core::global_parts! {
    pub static MENU_SAVE_DONE @ 0xBA67A7: u8 = in sa_core::input::FRONT_END_MENU_MANAGER;
    pub static MENU_SAVE_PHOTOS @ 0xBA6830: u8 = in sa_core::input::FRONT_END_MENU_MANAGER;
}


/// The inlined byte clamp: 255 when `v >= 255` or unordered, 0 when `v <= 0`, otherwise `v`.
fn clamp255(v: X87) -> X87 {
    let c255 = x(k(0x437f_0000));
    if !jp(v, c255, 0x5) {
        if jne(v, x(0.0), 0x41) {
            return x(0.0);
        }
        return v;
    }
    c255
}

/// `_ftol` of a clamped product, low byte.
fn ftol8(v: X87) -> u8 {
    ftol32(v) as u8
}

/// `CPostEffects::Render()` (0x7046E0). Nothing when `m_bDisableAllPostEffect`. TEXTUREADDRESS clamp,
/// `RwCameraEndUpdate(Scene.camera)`, the camera raster copied to `pRasterFrontBuffer`
/// (push context, `RenderFast(.., 0, 0)`, pop), `RsCameraBeginUpdate`. `s_ExtraMult` is initialised
/// once from the cap. `Fog()` when `m_bFog`.
///
/// Colours: the 8 timecycle post-fx floats through `_ftol` (low bytes); night / infrared vision set the
/// six RGB bytes to 64 (alphas kept). Pass 1 RGB times `gfLaRiotsLightMult` (`_ftol`, no clamp). With
/// a player ped, `s_ExtraMult` moves towards `GetLightingFromCol(false)` by at most `timestep * rate`
/// (`GetLightingFromCol` is called twice and `FindPlayerPed` three times, as the original), capped
/// at the cap; the factor is `(1 - extra / cap) * baseMult + 1` (1.0 without a player). Pass 1 RGB times
/// `mult1 * factor`, pass 2 RGB times `mult2 * factor`, each clamped to 0..255 (unordered: 255) and
/// `_ftol`ed; the original then clamps the six bytes once more (a no-op on bytes, not repeated).
///
/// Then: `ColourFilter(pass1, pass2)` (`m_bColorEnable`); darkness filter + `Radiosity(limit, 0, 2,
/// 255)` without night / infrared vision; speed FX (below); night vision (outside cutscenes) or the
/// switch-on count reset; infrared vision; radiosity (bypass limit or the timecycle's); rain grain;
/// grain; heat haze; underwater ripple; CCTV.ptr().addr(); the photo.
///
/// Bytes over gta-reversed: the speed-FX nitro value `2 * dot * (gas + 1)` is capped at 1.0; with
/// `m_bHeatHazeFX` set, or with heat haze / FX heat haze and underwaterness >= start,
/// `HeatHazeFX(1.0, false)` is called; the water depth darkness is 1.0 (not 0.0) when
/// `m_bWaterDepthDarkness` is off, and the ripple colour's alpha is 0; the photo path clears
/// `s_WaitForOneFrame` (gr sets it).
#[allow(clippy::cognitive_complexity)]
#[hook(addr = 0x7046e0, conv = cdecl, name = "CPostEffects::Render", expect = "A0 CF 02 C4 00 83 EC 10",
       route = "split", hazards = "heap-writes",
       recs = "grove-walk,driving",
       note = "camera end/begin update and a raster copy (RW heap, D3D); the photo path writes a JPEG file (fopen probe loop) and suspends the timer")]
pub fn post_effects_render() {
    if gb(DISABLE_ALL) != 0 {
        return;
    }
    rw_render_state_set(2, 3);
    let cam = g::<GPtr<u8>>(SCENE_CAMERA).read();
    rw_camera_end_update(cam);
    rw_raster_push_context(RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read());
    let cam = g::<GPtr<u8>>(SCENE_CAMERA).read();
    rw_raster_render_fast(rd::<GPtr<u8>>(cam, 0x60), 0, 0);
    rw_raster_pop_context();
    rs_camera_begin_update(g::<GPtr<u8>>(SCENE_CAMERA).read());
    if EXTRA_MULT_GUARD.ptr().cast::<u8>().read() & 1 == 0 {
        EXTRA_MULT_GUARD.set(EXTRA_MULT_GUARD.get() | 1);
        EXTRA_MULT.ptr().cast::<u32>().write(EXTRA_CAP.get());
    }
    if FOG.get() != 0 {
        post_fog();
    }

    // pass 1 = c[0..4], pass 2 = c[4..8]
    let mut c = [0u8; 8];
    for (i, b) in c.iter_mut().enumerate() {
        *b = ftol32(x(gf(POSTFX_COLOURS + 4 * i))) as u8;
    }
    for flag in [NIGHT_VISION, INFRARED_VISION] {
        if gb(flag) != 0 {
            for i in [0, 1, 2, 4, 5, 6] {
                c[i] = 0x40;
            }
        }
    }
    for b in &mut c[0..3] {
        *b = ftol32(xi(i32::from(*b)).fmul_m(LA_RIOTS_LIGHT_MULT.get())) as u8;
    }

    let factor = if !find_player_ped(-1).is_null() {
        let step = x(gf(TIME_STEP)).fmul_m(EXTRA_RATE.get()).to_f32();
        let l = X87::from_f64_exact(get_lighting_from_col(find_player_ped(-1), 0));
        let near = !jp(l.fsub_m(EXTRA_MULT.get()).fabs(), x(step), 0x5);
        let l2 = X87::from_f64_exact(get_lighting_from_col(find_player_ped(-1), 0));
        let v = if near {
            l2
        } else {
            let e = x(EXTRA_MULT.get());
            if jne(l2, e, 0x41) { e.fsub_m(step) } else { e.fadd_m(step) }
        };
        EXTRA_MULT.set(v.to_f32());
        if !jne(x(EXTRA_MULT.get()), x(EXTRA_CAP.ptr().cast::<f32>().read()), 0x41) {
            EXTRA_MULT.ptr().cast::<u32>().write(EXTRA_CAP.get());
        }
        x(EXTRA_MULT.get()).fdiv_m(EXTRA_CAP.ptr().cast::<f32>().read()).fsubr_m(1.0).fmul_m(EXTRA_BASE_MULT.get()).fadd_m(1.0)
    } else {
        x(1.0)
    };
    let m1 = x(COLOR1_MULT.get()).fmul(factor);
    for b in &mut c[0..3] {
        *b = ftol8(clamp255(xi(i32::from(*b)).fmul(m1)));
    }
    let m2 = factor.fmul_m(COLOR2_MULT.get());
    for b in &mut c[4..7] {
        *b = ftol8(clamp255(xi(i32::from(*b)).fmul(m2)));
    }

    if COLOR_ENABLE.get() != 0 {
        colour_filter(u32::from_le_bytes([c[0], c[1], c[2], c[3]]), u32::from_le_bytes([c[4], c[5], c[6], c[7]]));
    }
    if DARKNESS_FILTER.get() != 0 && gb(NIGHT_VISION) == 0 && gb(INFRARED_VISION) == 0 {
        darkness_filter(DARKNESS_ALPHA.ptr().cast::<u32>().read());
        radiosity(gd(0x8d_50f8), 0, 2, 0xff);
    }
    if SPEED_FX_TEST_MODE.get() != 0 {
        set_speed_fx_manual(0x3f80_0000);
    }
    if gb(SPEED_FX) != 0 && SPEED_FX_USER.get() != 0 && SPEED_FX_USER_FRAME.get() != 0 {
        speed_fx_block();
    }

    SPEED_FX_MANUAL.set(0);
    SPEED_FX_USER_FRAME.set(1);
    let in_cut = u8::from(CUTSCENE_RUNNING.get() != 0 || CUTSCENE_PROCESSING.get() != 0);
    IN_CUTSCENE.set(in_cut);
    let mut in_cut = in_cut;
    if gb(NIGHT_VISION) != 0 {
        if in_cut == 0 {
            night_vision(gd(0x8d_50ac));
            grain(gd(0x8d_50a8), 1);
            in_cut = IN_CUTSCENE.get();
        }
    } else {
        // m_fNightVisionSwitchOnFXCount = m_fNightVisionSwitchOnFXTime
        NIGHT_VISION_SWITCH_ON_FX_COUNT.ptr().cast::<u32>().write(gd(0x8d_50b0));
    }
    if gb(INFRARED_VISION) != 0 && in_cut == 0 {
        infrared_vision(gd(0x8d_50cc), gd(0x8d_50d0));
        grain(gd(0x8d_50b4), 1);
    }
    if RADIOSITY.get() != 0 && DARKNESS_FILTER.get() == 0 {
        // CTimeCycle::m_CurrentColours.m_nHighLightMinIntensity (0xB7C53C) or m_RadiosityIntensityLimit
        let limit = if RADIOSITY_BYPASS.get() == 0 { gd(0xb7_c53c) } else { gd(0x8d_5114) };
        radiosity(limit, gd(0x8d_510c), gd(0x8d_5110), gd(0x8d_5118));
    }

    rain_grain();
    if GRAIN_ENABLE.get() != 0 {
        grain(gd(0x8d_5094), 1);
    }
    heat_haze();
    under_water();
    if CCTV.get() != 0 {
        cctv();
    }
    photo();
}

/// The speed-FX part (0x704DA2..0x704E92).
fn speed_fx_block() {
    let veh = Vehicle::from(find_player_vehicle(-1, 0));
    if jp(x(SPEED_FX_MANUAL.ptr().cast::<f32>().read()), x(0.0), 0x44) {
        speed_fx(SPEED_FX_MANUAL.get());
        return;
    }
    let mut any = true;
    if veh.is_null() {
        any = false;
    } else {
        let ty = veh.sub_kind().raw().read() as u32;
        if (3..=6).contains(&ty) {
            any = false;
        } else if ty == 0 && (veh.handling_flags_int_value().read() as u32) & 0x8_0000 != 0 && !jp(x(rd::<f32>(veh.into(), 0x8a4)), x(0.0), 0x5) {
            let fwd = veh.matrix().get().ptr().byte_add(0x10);
            let dot = X87::from_f64_exact(dot_product(veh.ptr().byte_add(0x44), fwd).to_f64());
            // 0.2 (0x858CC4)
            if !jne(dot, x(k(0x3e4c_cccd)), 0x41) {
                let v = dot.fmul(x(veh.gas_pedal().read()).fadd_m(1.0));
                let v = v.fadd(v);
                let arg = if jne(v, x(1.0), 0x41) { v.to_f32().to_bits() } else { 0x3f80_0000 };
                set_speed_fx_manual(arg);
                speed_fx(SPEED_FX_MANUAL.get());
                return;
            }
        }
    }
    if CUTSCENE_RUNNING.get() == 0 && any {
        let m = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(find_player_speed(-1))));
        if sa_core::options::enabled(sa_core::options::Feature::SpeedBlur) {
            speed_fx(m.to_f32().to_bits());
        }
    }
}

/// Rain grain (0x704FBB..0x705080): `s_CurrentStrength` steps towards `128 * Rain` (incremented when
/// below, then decremented when the new value is above; unordered changes nothing), floored at 0;
/// `Grain(strength / 4, true)` outside no-rain zones, with underwaterness <= 0, in area 0 and the
/// camera at z <= 900.
fn rain_grain() {
    let mut cur = CURRENT_STRENGTH.get();
    if RAIN_ENABLE.get() == 0 && cur == 0 {
        return;
    }
    // 128 (0x858BF4)
    let r = x(RAIN.get()).fmul_m(k(0x4300_0000));
    if !jp(xi(CURRENT_STRENGTH.get()), r, 0x5) {
        cur = cur.wrapping_add(1);
        CURRENT_STRENGTH.set(cur);
    }
    if !jne(xi(CURRENT_STRENGTH.get()), r, 0x41) {
        cur = cur.wrapping_sub(1);
    }
    let cur = if cur < 0 { 0 } else { cur };
    CURRENT_STRENGTH.set(cur);
    if cam_no_rain() != 0 || player_no_rain() != 0 {
        return;
    }
    if jp(x(UNDER_WATERNESS.get()), x(0.0), 0x41) || g::<u32>(CURR_AREA).read() != 0 {
        return;
    }
    let m = CAM_ENTITY.get();
    let pos = if m.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { m.byte_add(0x30) };
    // 900 (0x858978)
    if jp(x(rd::<f32>(pos, 8)), x(k(0x4461_0000)), 0x41) {
        return;
    }
    grain((CURRENT_STRENGTH.get() / 4) as u32, 1);
}

/// Heat haze (0x705099..0x70511E).
fn heat_haze() {
    let start = || x(WATER_FX_START.get());
    let uw = || x(UNDER_WATERNESS.get());
    if HEAT_HAZE_FX.get() != 0 {
        heat_haze_fx(0x3f80_0000, 0);
        return;
    }
    let enabled = HEAT_HAZE_ENABLED.get();
    let heat_pos = !jne(x(WEATHER_HEAT_HAZE.get()), x(0.0), 0x41);
    if heat_pos || enabled != 0 {
        if !jne(uw(), start(), 0x1) {
            heat_haze_fx(0x3f80_0000, 0);
        } else if !jne(x(WEATHER_HEAT_HAZE.get()), x(0.0), 0x41) {
            heat_haze_fx(WEATHER_HEAT_HAZE_CONTROL.get(), 0);
        } else if enabled != 0 {
            heat_haze_fx(0x3f80_0000, 1);
        }
    } else if !jne(uw(), start(), 0x1) {
        heat_haze_fx(0x3f80_0000, 0);
    }
}

/// Underwater ripple (0x70511E..0x7052A4). Without `m_waterEnable` and with underwaterness below the
/// start (or unordered) `s_WaterGreen = 0`. Otherwise the colour is `min(r + 184, 255)`, `min(g +
/// ftol(green + 184), 255)` (signed), `min(b + 184, 255)` times the depth darkness `1 - min(depth,
/// full) / full` (1.0 when the flag is off), `_ftol`ed, alpha 0 (the high byte of the clamped red
/// int). `s_WaterGreen = min(green + timestep, 24)`; `UnderWaterRipple(colour, (width / 640) *
/// (green / 24) * xoffset, (height / 448) * yoffset, strength, speed, freq)`.
fn under_water() {
    if WATER_ENABLE.get() == 0 && jne(x(UNDER_WATERNESS.get()), x(WATER_FX_START.get()), 0x1) {
        WATER_GREEN.ptr().cast::<u32>().write(0);
        return;
    }
    let mut d = x(1.0);
    if WATER_DEPTH_DARKNESS.get() != 0 {
        let wd = x(WEATHER_WATER_DEPTH.get());
        let full = WATER_FULL_DARKNESS.get();
        let v = if jne(wd, x(full), 0x41) { wd } else { x(WATER_FULL_DARKNESS.get()) };
        d = v.fdiv_m(WATER_FULL_DARKNESS.get()).fsubr_m(1.0);
    }
    let col = gd(0x8d_5140);
    let b = i32::from(gb(0x8d_5142));
    // 184 (0x872660)
    let e = ftol32(x(WATER_GREEN.get()).fadd_m(k(0x4338_0000)));
    let cl = |v: i32| if v > 0xff { 0xff } else { v };
    let ri = cl((col & 0xff) as i32 + 0xb8);
    let gi = cl((((col >> 8) & 0xff) as i32).wrapping_add(e));
    let bi = cl(b + 0xb8);
    let r8 = ftol8(xi(ri).fmul(d));
    let g8 = ftol8(xi(gi).fmul(d));
    let b8 = ftol8(xi(bi).fmul(d));
    let colour = u32::from_le_bytes([r8, g8, b8, 0]);
    let v = x(gf(TIME_STEP)).fadd_m(WATER_GREEN.get());
    WATER_GREEN.set(v.to_f32());
    // 24 (0x85F114)
    if !jne(v, x(k(0x41c0_0000)), 0x41) {
        WATER_GREEN.ptr().cast::<u32>().write(0x41c0_0000);
    }
    // 1/448 (0x859524), 1/640 (0x859520), 1/24 (0x87265C)
    let yo = xi(RS_MAXIMUM_HEIGHT.get()).fmul_m(k(0x3b12_4925)).fmul_m(FILTER_Y_OFFSET.get()).to_f32();
    let w = xi(RS_MAXIMUM_WIDTH.get()).fmul_m(k(0x3acc_cccd));
    let xo = w.fmul(x(WATER_GREEN.get()).fmul_m(k(0x3d2a_aaab))).fmul_m(FILTER_X_OFFSET.get()).to_f32();
    under_water_ripple(colour, xo.to_bits(), yo.to_bits(), gd(0x8d_512c), gd(0x8d_5138), gd(0x8d_513c));
}

/// The photo (0x7052B2..0x7053E3). A taken photo with the menu's save done clears `ms_bTakePhoto` and
/// `m_bSavePhotoFromScript`. Without `s_WaitForOneFrame`: a photo arms it (and `s_SavePhotoToGallery`
/// when the menu saves photos). With it and a photo: it is cleared, the timer suspended; to the
/// gallery: weapon peds rendered and their list cleared, `SetDirMyDocuments`, the first
/// `Gallery\gallery%d.jpg` (from 1) that `fopen(.., "rb")` cannot open, `JPegCompressScreenToFile`,
/// `SetDir("")`; the timer resumed; the snapshot started unless the menu opens next frame; the three
/// photo flags cleared.
fn photo() {
    let mut take = TAKE_PHOTO.get();
    if take != 0 && MENU_SAVE_DONE.get() != 0 {
        take = 0;
        TAKE_PHOTO.set(0);
        SAVE_PHOTO_FROM_SCRIPT.set(0);
    }
    if WAIT_FOR_ONE_FRAME.get() == 0 {
        if take == 0 {
            return;
        }
        if MENU_SAVE_PHOTOS.get() != 0 {
            SAVE_TO_GALLERY.set(1);
        }
        WAIT_FOR_ONE_FRAME.set(1);
        return;
    }
    if take == 0 {
        return;
    }
    WAIT_FOR_ONE_FRAME.set(0);
    timer_suspend();
    if SAVE_TO_GALLERY.get() != 0 {
        render_weapon_peds_for_pc();
        link_list_clear(GPtr::from_addr(WEAPON_PEDS_FOR_PC));
        set_dir_my_documents();
        let buf = GPtr::<u8>::from_addr(G_STRING);
        let mut n: u32 = 1;
        sprintf1(buf, GPtr::from_addr(GALLERY_FMT), n);
        let mut f = fopen(buf, MODE_READ.ptr().cast());
        while !f.is_null() {
            n = n.wrapping_add(1);
            sprintf1(buf, GPtr::from_addr(GALLERY_FMT), n);
            fclose(f);
            f = fopen(buf, MODE_READ.ptr().cast());
        }
        jpeg_compress_screen_to_file(THE_CAMERA_RW.get(), buf);
        set_dir(GPtr::from_addr(EMPTY_STR));
    }
    timer_resume();
    if MENU_ACTIVATE_NEXT_FRAME.ptr().cast::<u8>().read() == 0 {
        SNAPSHOT_ACTIVE.ptr().cast::<u8>().write(1);
        SNAPSHOT_FRAMES.set(0);
    }
    SAVE_TO_GALLERY.set(0);
    TAKE_PHOTO.set(0);
    SAVE_PHOTO_FROM_SCRIPT.set(0);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_POST_EFFECTS_RENDER];
