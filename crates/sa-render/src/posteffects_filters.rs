//! FRONTIER-2 lane B (batch `frontier2-b1`): `CPostEffects` filters and script switches on the frontier (the manual
//! speed-FX value, the script darkness filter switch and the darkness filter, the night-vision and CCTV overlays, the
//! infrared heat-object lights). Ported from the 1.0 US bytes; gta-reversed `PostEffects.cpp` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::bindings::{draw_quad, im_render_states_store, rs_restore, rs_set_immediate};
use crate::bindings::{rw_raster_pop_context, rw_raster_push_context, rw_raster_render_fast};
use crate::common::{ftol32, g, jp, x, xi};
use sa_core::bindings::{rs_camera_begin_update, rw_camera_end_update};
use sa_world::bindings::find_player_speed;
use sa_core::bindings::{get_current_time_in_cycles, get_cycles_per_millisecond, rw_raster_lock};
use sa_core::crt::{rand_at, srand, time as crt_time};
use sa_core::orig::at_site;
use sa_rwcore::bindings::rw_raster_unlock;
use crate::posteffects::BACK_BUFFER_VERTICES;
use sa_core::light::IR_HEAT_OBJECT_COL;
use sa_core::rdata;
use sa_core::rdata::ZERO;
use sa_core::platform::RS_MAXIMUM_WIDTH;
use sa_core::platform::RS_MAXIMUM_HEIGHT;
use sa_core::rdata::ONE;
use sa_core::rdata::HALF;
use crate::posteffects::IN_CUTSCENE;
use crate::posteffects::DARKNESS_FILTER;
use crate::posteffects::RASTER_FRONT_BUFFER;

sa_core::globals! {
    list GLOBALS;
    pub static INFRARED_VISION_FILTER_RADIUS @ 0x8D50B8: f32 = 0.003;
    pub static DARKNESS_ALPHA_DEFAULT @ 0x8D50F4: i32 = 170;
    pub static CCTV_COLOUR @ 0x8D50FC: u32 = 0x40000000;
    pub static DARKNESS_ALPHA @ 0x8D5204: i32 = 170;
    /// `CPostEffects::m_fSpeedFXManualSpeedCurrentFrame` (0xC402C8).
    pub static SPEED_FX_MANUAL @ 0xC402C8: u32 = 0;
    pub static FOG_ANGLE @ 0xC402DC: f32 = 0.0;
    /// `CPostEffects::Fog`'s radius and angle (0xC402E4 / 0xC402DC).
    pub static FOG_RADIUS @ 0xC402E4: f32 = 0.0;
    pub static NIGHT_VISION_SWITCH_ON_FX_COUNT @ 0xC40300: f32 = 0.0;
    pub static NUMBER_OF_RESEEDS @ 0xC4031C: u32 = 0;
}


orig! {
    /// `RwRenderStateSet(state, value)` (`RwGlobals` +0x20)
    fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
    /// `Light::StoreAndSetLightsForInfraredVisionHeatObjects()` (0x735E70)
    fn store_and_set_lights_for_infrared_heat_objects() = cdecl 0x735E70 => sa_core::light::store_and_set_lights_for_infrared_vision_heat_objects;
}

/// `CTimer::ms_fTimeStep` (0xB7CB5C), `m_FrameCounter` (0xB7CB84).
const TIME_STEP: usize = 0xB7_CB5C;
const FRAME_COUNTER: usize = 0xB7_CB84;

fn gf(a: usize) -> f32 {
    g::<f32>(a).read()
}

fn gu(a: usize) -> u32 {
    g::<u32>(a).read()
}

/// `fild dword [a]` stored as an f32 argument.
fn fild_f32(a: usize) -> u32 {
    xi(g::<i32>(a).read()).to_f32().to_bits()
}

/// `CPostEffects::SetSpeedFXManualSpeedCurrentFrame(float)` (0x700BE0): the value clamped to `[0, 1]` (`< 0` → 0,
/// `> 1` → 1; NaN is stored as given).
#[hook(addr = 0x700BE0, conv = cdecl, name = "CPostEffects::SetSpeedFXManualSpeedCurrentFrame",
       expect = "D9 44 24 04 D8 1D 50 8B 85 00", route = "L2", hazards = "none")]
pub fn set_speed_fx_manual_speed_current_frame(v: f32) {
    let cell = SPEED_FX_MANUAL.ptr().cast::<f32>();
    if !jp(x(v), x(gf(ZERO.ptr().addr())), 5) {
        cell.write(0.0);
    } else if !x(v).fcom(x(ONE.get())).test_any(0x41) {
        cell.write(1.0);
    } else {
        cell.write(v);
    }
}

/// `CPostEffects::ScriptDarknessFilterSwitch(bool on, int32 alpha)` (0x701170): the switch byte, then the alpha:
/// -1 → the default (0x8D50F4), else clamped to `[0, 255]`.
#[hook(addr = 0x701170, conv = cdecl, name = "CPostEffects::ScriptDarknessFilterSwitch",
       expect = "8A 44 24 04 A2 C4 02 C4 00", route = "L2", hazards = "none")]
pub fn script_darkness_filter_switch(on: u32, alpha: i32) {
    DARKNESS_FILTER.set(on as u8);
    let a = DARKNESS_ALPHA.ptr();
    if alpha == -1 {
        a.write(DARKNESS_ALPHA_DEFAULT.get());
    } else if alpha < 0 {
        a.write(0);
    } else {
        a.write(alpha.min(0xFF));
    }
}

/// `CPostEffects::DarknessFilter(int32 alpha)` (0x702F00): the immediate-mode states stored and set, a black
/// full-screen quad of `alpha` (no raster), the states restored (a tail jump).
#[hook(addr = 0x702F00, conv = cdecl, name = "CPostEffects::DarknessFilter", expect = "E8 BB DD FF FF",
       route = "L2", hazards = "none")]
pub fn darkness_filter(alpha: u32) {
    im_render_states_store();
    rs_set_immediate();
    draw_quad(0, 0, fild_f32(RS_MAXIMUM_WIDTH.ptr().addr()), fild_f32(RS_MAXIMUM_HEIGHT.ptr().addr()), 0, 0, 0, alpha, 0);
    rs_restore();
}

/// `CPostEffects::NightVision(RwRGBA)` (0x7011C0; the colour argument is never read). While the flash value
/// (0xC40300) is above 0 it falls by the time step (`<= 0` → 0, NaN kept) and `_ftol(value)` additive quads (states
/// 10 / 11 = 2, colour 8 8 8 255, size 0xC4015C / 0xC40160, the raster 0xC40158 read at entry) are drawn; then a
/// green modulating full-screen quad (10 = 1, 11 = 3, colour 0x20 0xFF 0x20 0xFF), the states restored (tail jump).
#[hook(addr = 0x7011C0, conv = cdecl, name = "CPostEffects::NightVision", expect = "D9 05 00 03 C4 00",
       route = "L2", hazards = "none")]
pub fn night_vision(_col: u32) {
    let flash = NIGHT_VISION_SWITCH_ON_FX_COUNT.ptr();
    let raster = gu(0xC4_0158);
    if !x(flash.read()).fcom(x(gf(ZERO.ptr().addr()))).test_any(0x41) {
        let v = x(flash.read()).fsub_m(gf(TIME_STEP));
        flash.write(v.to_f32());
        if !v.fcom(x(gf(ZERO.ptr().addr()))).test_parity(0x41) {
            flash.write(0.0);
        }
        im_render_states_store();
        rs_set_immediate();
        rw_render_state_set(0xA, 2);
        rw_render_state_set(0xB, 2);
        let n = ftol32(x(flash.read()));
        for _ in 0..n.max(0) {
            draw_quad(0, 0, fild_f32(0xC4_015C), fild_f32(0xC4_0160), 8, 8, 8, 0xFF, raster);
        }
        rs_restore();
    }
    im_render_states_store();
    rs_set_immediate();
    rw_render_state_set(0xA, 1);
    rw_render_state_set(0xB, 3);
    draw_quad(0, 0, fild_f32(RS_MAXIMUM_WIDTH.ptr().addr()), fild_f32(RS_MAXIMUM_HEIGHT.ptr().addr()), 0x20, 0xFF, 0x20, 0xFF, 0);
    rs_restore();
}

/// `CPostEffects::InfraredVisionStoreAndSetLightsForHeatObjects(CPed*)` (0x701320): with infrared vision on and post
/// effects not disabled, the four heat colour words 0x8D50BC..0x8D50C8 are saved; for a dying ped (state +0x530 ==
/// 0x37) `t = |frame counter - ped +0x750| * 0.0001` fades them (0x8D50BC -= t, below 0 → 0; 0x8D50C0 = 0; 0x8D50C4
/// += t, above 1 → 1); `Light::StoreAndSetLightsForInfraredVisionHeatObjects()`, then the saved words written back.
#[hook(addr = 0x701320, conv = cdecl, name = "CPostEffects::InfraredVisionStoreAndSetLightsForHeatObjects",
       expect = "51 A0 B9 02 C4 00", route = "L2", hazards = "none")]
pub fn infrared_vision_store_and_set_lights_for_heat_objects(ped: GPtr<u8>) {
    if g::<u8>(0xC4_02B9).read() == 0 || IN_CUTSCENE.get() != 0 {
        return;
    }
    let c4 = gu(0x8D_50C4);
    let c8 = gu(0x8D_50C8);
    let bc = IR_HEAT_OBJECT_COL.ptr().cast::<u32>().read();
    let c0 = gu(0x8D_50C0);
    if sa_core::field::rd::<u32>(ped, 0x530) == 0x37 {
        let d = g::<i32>(FRAME_COUNTER).read().wrapping_sub(sa_core::field::rd::<i32>(ped, 0x750));
        let t = xi(d.wrapping_abs()).fmul_m(rdata::ONE_OVER_10000.get());
        let v = x(IR_HEAT_OBJECT_COL.ptr().cast::<f32>().read()).fsub(t);
        IR_HEAT_OBJECT_COL.ptr().cast::<f32>().write(v.to_f32());
        if !v.fcom(x(gf(ZERO.ptr().addr()))).test_parity(5) {
            IR_HEAT_OBJECT_COL.ptr().cast::<u32>().write(0);
        }
        g::<u32>(0x8D_50C0).write(0);
        g::<f32>(0x8D_50C4).write(x(gf(0x8D_50C4)).fadd(t).to_f32());
        if !x(gf(0x8D_50C4)).fcom(x(ONE.get())).test_any(0x41) {
            g::<u32>(0x8D_50C4).write(0x3F80_0000);
        }
    }
    store_and_set_lights_for_infrared_heat_objects();
    g::<u32>(0x8D_50C0).write(c0);
    IR_HEAT_OBJECT_COL.ptr().cast::<u32>().write(bc);
    g::<u32>(0x8D_50C8).write(c8);
    g::<u32>(0x8D_50C4).write(c4);
}

/// `CPostEffects::CCTV()` (0x702F40): state 2 = 3; the camera's frame buffer (`Scene.camera` 0xC1703C +0x60) is
/// copied into the front-buffer copy (0xC402D8) between `RwCameraEndUpdate` / `RsCameraBeginUpdate`; `n =
/// _ftol(H * 0.002232143 * 2)`; states 9 = 1, 14 = 0, 6 = 1, 8 = 0, 1 = the copy, 12 = 1, 10 = 5, 11 = 6; the
/// immediate-mode states stored and set; `H / (2n)` (`idiv`) bands of height n every 2n pixels (x 0, width W) in
/// the CCTV colour (0x8D50FC: r, g and the byte 0x8D50FE as b, alpha 255) with the copy as raster; the states
/// restored (tail jump).
#[hook(addr = 0x702F40, conv = cdecl, name = "CPostEffects::CCTV", expect = "83 EC 08 A1 24 7B C9 00",
       route = "L2", hazards = "none")]
pub fn cctv() {
    rw_render_state_set(2, 3);
    let cam = g::<GPtr<u8>>(0xC1_703C);
    rw_camera_end_update(cam.read());
    rw_raster_push_context(RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read());
    rw_raster_render_fast(sa_core::field::rd(cam.read(), 0x60), 0, 0);
    rw_raster_pop_context();
    rs_camera_begin_update(cam.read());
    let mut y = 0i32;
    let n = ftol32({
        let h = xi(RS_MAXIMUM_HEIGHT.get()).fmul_m(rdata::ONE_OVER_448.get());
        h.fadd(h)
    });
    let step = n.wrapping_add(n);
    let mut count = RS_MAXIMUM_HEIGHT.get().wrapping_div(step);
    rw_render_state_set(9, 1);
    rw_render_state_set(0xE, 0);
    rw_render_state_set(6, 1);
    rw_render_state_set(8, 0);
    rw_render_state_set(1, RASTER_FRONT_BUFFER.get());
    rw_render_state_set(0xC, 1);
    rw_render_state_set(0xA, 5);
    rw_render_state_set(0xB, 6);
    im_render_states_store();
    rs_set_immediate();
    if count > 0 {
        let h = X87::from_i32(n).to_f32().to_bits();
        while count > 0 {
            let col = CCTV_COLOUR.get();
            let b = u32::from(g::<u8>(0x8D_50FE).read());
            draw_quad(0, xi(y).to_f32().to_bits(), fild_f32(RS_MAXIMUM_WIDTH.ptr().addr()), h, col, (col >> 8) & 0xFF, b, 0xFF, RASTER_FRONT_BUFFER.get());
            y = y.wrapping_add(step);
            count -= 1;
        }
    }
    rs_restore();
}

/// `CPostEffects::Fog()` (0x704150): the immediate-mode states stored and set, texture filter (9) = 2. The fog
/// radius (0xC402E4) grows by `time step * 0.25` up to 160 while the player's speed magnitude is above 0.06, else
/// shrinks by it down to 0. Ten quads of `2W/3 x 2H/3` in the sky-bottom colour (words 0xB7C4CA / CC / CE), alpha
/// 11, the clouds' texture raster (`*[0xC6BFC8]`, read at entry), at `angle = (36 i + 0xC402DC) deg`:
/// `(cos * (W/4 + radius) + W/2 - W/3, sin * (H/4 + radius) + H/2 - H/3)`; ten more at `-(36 i + angle) deg` with
/// `0.35 W` / `0.35 H` instead of the quarters. The fog angle grows by `time step / 6`; the states restored (tail
/// jump). Each scaled screen size is stored as an f32 local first, as in the original.
#[hook(addr = 0x704150, conv = cdecl, name = "CPostEffects::Fog", expect = "83 EC 28 A1 C8 BF C6 00",
       route = "L2", hazards = "x87-transcendental")]
pub fn post_fog() {
    let raster = sa_core::field::rd::<u32>(g::<GPtr<u8>>(0xC6_BFC8).read(), 0);
    im_render_states_store();
    rs_set_immediate();
    rw_render_state_set(9, 2);
    let half = HALF.get();
    let w = xi(RS_MAXIMUM_WIDTH.get());
    let l4 = x(half).fmul(w).to_f32();
    let h = xi(RS_MAXIMUM_HEIGHT.get());
    let l0 = x(half).fmul(h).to_f32();
    let lc = w.fmul_m(rdata::TWO_THIRDS.get()).to_f32();
    let l8 = h.fmul_m(rdata::TWO_THIRDS.get()).to_f32();
    let v = find_player_speed(-1);
    let (vx, vy, vz) = (x(sa_core::field::rd(v, 0)), x(sa_core::field::rd(v, 4)), x(sa_core::field::rd(v, 8)));
    let mag = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt();
    let step = x(gf(TIME_STEP)).fmul_m(rdata::QUARTER.get());
    let radius = FOG_RADIUS.ptr();
    if mag.fcom(x(rdata::SIX_HUNDREDTHS.get())).test_any(0x41) {
        let r = step.fsubr_m(radius.read());
        radius.write(r.to_f32());
        if !jp(r, x(gf(ZERO.ptr().addr())), 5) {
            radius.write(0.0);
        }
    } else {
        let r = step.fadd_m(radius.read());
        radius.write(r.to_f32());
        if !r.fcom(x(rdata::ONE_HUNDRED_SIXTY.get())).test_any(0x41) {
            FOG_RADIUS.ptr().cast::<u32>().write(0x4320_0000);
        }
    }
    let f20 = x(l0).fmul_m(half).to_f32();
    let f18 = x(l8).fmul_m(half).to_f32();
    let f24 = x(l4).fmul_m(half).to_f32();
    let f1c = x(lc).fmul_m(half).to_f32();
    let (r, gg, b) = (sky_bottom(0), sky_bottom(2), sky_bottom(4));
    // `(sin, cos)` of each quad's angle on the stack; `ky` / `kx` are the per-ring y / x radii
    let ring = |neg: bool, ky: f32, kx: f32| {
        for i in 0..10 {
            let mut a = xi(i).fmul_m(rdata::THIRTY_SIX.get()).fadd_m(FOG_ANGLE.get());
            if neg {
                a = a.fchs();
            }
            let a = a.fmul_m(rdata::PI_OVER_180.get());
            let py = a.fsin().fmul(x(ky).fadd_m(radius.read())).fadd_m(l0).fsub_m(f18).to_f32();
            let px = a.fcos().fmul(x(kx).fadd_m(radius.read())).fadd_m(l4).fsub_m(f1c).to_f32();
            draw_quad(px.to_bits(), py.to_bits(), lc.to_bits(), l8.to_bits(), r, gg, b, 0xB, raster);
        }
    };
    ring(false, f20, f24);
    let k7 = rdata::SEVEN_TENTHS.get();
    ring(true, x(l0).fmul_m(k7).to_f32(), x(l4).fmul_m(k7).to_f32());
    let a = x(gf(TIME_STEP)).fmul_m(rdata::ONE_SIXTH.get()).fadd_m(FOG_ANGLE.get());
    FOG_ANGLE.set(a.to_f32());
    rs_restore();
}


/// A word of `CTimeCycle::m_CurrentColours`' sky-bottom colour (0xB7C4CA + `o`), zero-extended.
fn sky_bottom(o: usize) -> u32 {
    u32::from(g::<u16>(0xB7_C4CA + o).read())
}

/// Sets the four post-effect quad UVs (0xC401EC.. in vertex order) from the front-buffer rectangle
/// `ms_imf.fFrontBufferU1 / V1 / U2 / V2` (0xC40164 / 0xC40168 / 0xC4016C / 0xC40170).
fn set_front_buffer_uvs() {
    let (u1, v1, u2, v2) = (gu(0xC4_0164), gu(0xC4_0168), gu(0xC4_016C), gu(0xC4_0170));
    for (a, v) in [(0xC4_01EC, u1), (0xC4_0208, u2), (0xC4_01F0, v1), (0xC4_020C, v1), (0xC4_0224, u1), (0xC4_0228, v2),
                   (0xC4_0240, u2), (0xC4_0244, v2)] {
        g::<u32>(a).write(v);
    }
}

/// The default quad UVs: (0, 0), (1, 0), (0, 1), (1, 1).
fn set_default_uvs() {
    for (a, v) in [(0xC4_01EC, 0), (0xC4_01F0, 0), (0xC4_0208, 0x3F80_0000), (0xC4_020C, 0), (0xC4_0224, 0),
                   (0xC4_0228, 0x3F80_0000), (0xC4_0240, 0x3F80_0000), (0xC4_0244, 0x3F80_0000)] {
        g::<u32>(a).write(v);
    }
}

/// `CPostEffects::InfraredVision(RwRGBA colour, RwRGBA main)` (0x703F80): the front-buffer copy raster (0xC40158,
/// read at entry) and the immediate-mode states; blend 10 / 11 = 2; four additive quads `j = 1..4` at
/// `-j*r, -j*r` of `W + 2 j r` x `H + 2 j r` (`r = 0x8D50B8 * 100` as an f32 local) with the front-buffer UVs,
/// colour bytes from the argument dwords at +0, +1, +2 (the last two reach into `main`'s bytes, pushed as
/// dwords), alpha 255; default UVs, blend 10 = 1 / 11 = 3, a full-screen 255 64 255 quad without a raster, the
/// states restored and `SetFilterMainColour(raster, main)` (a tail jump writing the raster over the first argument
/// slot; the loop counter also lives in that slot).
#[hook(addr = 0x703F80, conv = cdecl, name = "CPostEffects::InfraredVision", expect = "83 EC 08 A1 58 01 C4 00",
       route = "L2", hazards = "stack-residue",
       note = "the loop counter and the tail call's raster are written over its own first argument slot")]
pub fn infrared_vision(colour: u32, main: u32) {
    let raster = gu(0xC4_0158);
    im_render_states_store();
    rs_set_immediate();
    rw_render_state_set(0xA, 2);
    rw_render_state_set(0xB, 2);
    let step = x(INFRARED_VISION_FILTER_RADIUS.get()).fmul_m(rdata::HUNDRED.get()).to_f32();
    let (r, gg, b) = (colour, (colour >> 8) | (main << 24), (colour >> 16) | (main << 16));
    for j in 1..=4 {
        set_front_buffer_uvs();
        let v = xi(j).fmul_m(step);
        let two = v.fadd(v);
        let neg = v.fchs().to_f32().to_bits();
        let h = xi(RS_MAXIMUM_HEIGHT.get()).fadd(two).to_f32().to_bits();
        let w = xi(RS_MAXIMUM_WIDTH.get()).fadd(two).to_f32().to_bits();
        draw_quad(neg, neg, w, h, r, gg, b, 0xFF, gu(0xC4_0158));
    }
    set_default_uvs();
    rw_render_state_set(0xA, 1);
    rw_render_state_set(0xB, 3);
    draw_quad(0, 0, fild_f32(RS_MAXIMUM_WIDTH.ptr().addr()), fild_f32(RS_MAXIMUM_HEIGHT.ptr().addr()), 0xFF, 0x40, 0xFF, 0xFF, 0);
    rs_restore();
    set_filter_main_colour(raster, main);
}

/// `CPostEffects::SetFilterMainColour(RwRaster*, RwRGBA)` (0x703520; the raster is never read): states 9 = 1,
/// 14 = 0, 6 = 0, 8 = 0, raster = the front-buffer copy (0xC402D8), 12 = 1; the four screen vertices (0xC400D8,
/// colour +0x10) get the colour as 0xAARRGGBB; 10 = 2, 11 = 7; `RwIm2DRenderIndexedPrimitive(TRILIST, .., 4,
/// 0x8D5174, 6)`; 14 = 0, 6 = 1, 8 = 1, 1 = 0, 12 = 0, 10 = 5 and, through a tail jump that writes over its own
/// argument slots, 11 = 6.
#[hook(addr = 0x703520, conv = cdecl, name = "CPostEffects::SetFilterMainColour", expect = "A1 24 7B C9 00 56 6A 01",
       route = "L2", hazards = "stack-residue",
       note = "its last RwRenderStateSet is a tail jump with (0xB, 6) written over its own argument slots")]
pub fn set_filter_main_colour(_raster: u32, colour: u32) {
    rw_render_state_set(9, 1);
    rw_render_state_set(0xE, 0);
    rw_render_state_set(6, 0);
    rw_render_state_set(8, 0);
    rw_render_state_set(1, RASTER_FRONT_BUFFER.get());
    rw_render_state_set(0xC, 1);
    let [r, gg, b, a] = colour.to_le_bytes();
    let col = (u32::from(a) << 24) | (u32::from(r) << 16) | (u32::from(gg) << 8) | u32::from(b);
    for v in 0..4 {
        g::<u32>(0xC4_00E8 + v * 0x1C).write(col);
    }
    rw_render_state_set(0xA, 2);
    rw_render_state_set(0xB, 7);
    crate::mvpd_r3::im2d_render_indexed(3, BACK_BUFFER_VERTICES.ptr().cast(), 4, g(0x8D_5174), 6);
    rw_render_state_set(0xE, 0);
    rw_render_state_set(6, 1);
    rw_render_state_set(8, 1);
    rw_render_state_set(1, 0);
    rw_render_state_set(0xC, 0);
    rw_render_state_set(0xA, 5);
    rw_render_state_set(0xB, 6);
}

/// `CPostEffects::Grain(int32 strength, bool update)` (0x7037C0). With `update` (its low byte) the grain raster
/// (0xC402B0) is locked for writing and refilled: `srand(time(NULL) + CTimer ms)`, then `srand(cycles / cycles per
/// ms)`; each of the 0x10000 texels takes one `rand()` byte in all four channels, and every 100th texel first
/// reseeds with `srand(time(NULL) + ++reseeds (0xC4031C) + ms)`; unlocked. Then the immediate-mode states, texture
/// address (2) = wrap, filter (9) = linear; `ux = 1.5` (`W / 640 * 1.5` above 640 wide), `uy = H / W * ux` (the
/// screen sizes as f32 locals) as the quad's UVs; a full-screen white quad of alpha `strength` with the grain
/// raster; default UVs; the states restored (tail jump). The original's first `srand` and the reseeds take the
/// wall clock (`time`), as here. rand site 0x703852; srand sites 0x7037F5 / 0x70380F / 0x70384A.
#[hook(addr = 0x7037C0, conv = cdecl, name = "CPostEffects::Grain", expect = "8A 44 24 08 83 EC 08 84 C0",
       route = "L2", hazards = "heap-writes",
       note = "reseeds the CRT rand from the wall clock (time()) while refilling the grain texture")]
pub fn grain(strength: u32, update: u32) {
    let grain = 0xC4_02B0;
    if update as u8 != 0 {
        let mut p = rw_raster_lock(g::<GPtr<u8>>(grain).read(), 0, 1).wrapping_add(2);
        let ms = gu(TIME_MS);
        let seed = crt_time(GPtr::from_addr(0)).wrapping_add(ms);
        at_site(0x70_37FA, || srand(seed));
        let c = get_current_time_in_cycles();
        let seed = c / get_cycles_per_millisecond();
        at_site(0x70_3814, || srand(seed));
        let mut n = 0u32;
        for _ in 0..0x10000 {
            n += 1;
            if n >= 100 {
                let reseeds = NUMBER_OF_RESEEDS.ptr();
                reseeds.write(reseeds.read().wrapping_add(1));
                let ms = gu(TIME_MS);
                n = 0;
                let seed = crt_time(GPtr::from_addr(0)).wrapping_add(reseeds.read()).wrapping_add(ms);
                at_site(0x70_384F, || srand(seed));
            }
            let v = rand_at(0x70_3857) as u8;
            for o in [1u32, 0, 0xFFFF_FFFF, 0xFFFF_FFFE] {
                GPtr::<u8>::from_addr(p.wrapping_add(o) as usize).write(v);
            }
            p = p.wrapping_add(4);
        }
        rw_raster_unlock(g::<GPtr<u8>>(grain).read());
    }
    im_render_states_store();
    rs_set_immediate();
    rw_render_state_set(2, 1);
    rw_render_state_set(9, 2);
    let mut ux = x(rdata::ONE_AND_A_HALF.get());
    if RS_MAXIMUM_WIDTH.get() > 0x280 {
        ux = xi(RS_MAXIMUM_WIDTH.get()).fmul_m(rdata::ONE_OVER_640.get()).fmul_m(rdata::ONE_AND_A_HALF.get());
    }
    let h = fild_f32(RS_MAXIMUM_HEIGHT.ptr().addr());
    let w = fild_f32(RS_MAXIMUM_WIDTH.ptr().addr());
    let uy = x(f32::from_bits(h)).fdiv_m(f32::from_bits(w)).fmul(ux).to_f32().to_bits();
    let ux = ux.to_f32().to_bits();
    for (a, v) in [(0xC4_01EC, 0), (0xC4_01F0, 0), (0xC4_020C, 0), (0xC4_0224, 0), (0xC4_0244, uy), (0xC4_0208, ux),
                   (0xC4_0228, uy), (0xC4_0240, ux)] {
        g::<u32>(a).write(v);
    }
    draw_quad(0, 0, w, h, 0xFF, 0xFF, 0xFF, strength, gu(grain));
    set_default_uvs();
    rs_restore();
}

/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84).
const TIME_MS: usize = 0xB7_CB84;

pub const HOOKS: &[HookReg] = &[
    HOOK_SET_SPEED_FX_MANUAL_SPEED_CURRENT_FRAME,
    HOOK_SCRIPT_DARKNESS_FILTER_SWITCH,
    HOOK_DARKNESS_FILTER,
    HOOK_NIGHT_VISION,
    HOOK_INFRARED_VISION_STORE_AND_SET_LIGHTS_FOR_HEAT_OBJECTS,
    HOOK_CCTV,
    HOOK_POST_FOG,
    HOOK_INFRARED_VISION,
    HOOK_SET_FILTER_MAIN_COLOUR,
    HOOK_GRAIN,
];
