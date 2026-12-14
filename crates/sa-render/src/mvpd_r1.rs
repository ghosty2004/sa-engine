//! WRITER-MVP-D (batch `mvpd-render-1`): the real-time shadow pipeline of the in-world frame —
//! `CShadowCamera` (centre, raster invert / resample / blur, outline border, quad helper),
//! `CRealTimeShadow` (update, light, texture), `CRealTimeShadowManager::Update` and
//! `CShadows::StoreRealTimeShadow` / `StoreShadowToBeRendered` (texture overload).
//!
//! Ported from the 1.0 US bytes; gta-reversed `ShadowCamera.cpp`, `RealTimeShadow.cpp`,
//! `RealTimeShadowManager.cpp` and `Shadows.cpp` as reading aids. x87 arithmetic follows the
//! original's instruction order on the `sa_math::x87::X87` model. Vertex buffers the original builds
//! in its own frame are built in Rust locals; the fields it leaves unwritten (texture coordinates of
//! untextured quads) are zero here (hazard `uninit-locals`).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{g, jp, k, rd, wr, x};

use crate::bindings::rw_texture_set_raster;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::get_first_atomic;
use sa_rwcore::bindings::rp_clump_for_all_atomics;
use sa_core::bindings::rw_camera_begin_update;
use sa_core::bindings::rw_camera_end_update;
use sa_rwcore::bindings::rw_frame_update_objects;
use sa_core::bindings::rw_im2d_render_primitive as im2d_render_primitive;
use sa_core::bindings::rw_matrix_update;
use sa_rwcore::bindings::rw_raster_destroy;
use sa_core::bindings::rw_v3d_transform_points;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::rw_frame_ortho_normalize;
use sa_core::bindings::ped_get_bone_position;
use crate::bindings::rw_im2d_render_indexed_primitive as im2d_render_indexed_primitive;
use crate::bindings::shadow_camera_set_light;
use sa_core::bindings::rw_camera_clear;
use sa_rwcore::bindings::rw_raster_create;
use sa_world::bindings::camera_is_sphere_visible;
use sa_core::bindings::rw_frame_rotate;
use crate::bindings::calc_ped_shadow_values;
orig! {
    /// `RwRenderStateSet` (`RwEngineInstance` slot 0x20)
    fn rs(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
    /// `CShadowCamera::Update(RpAtomic*)` (0x705C80)
    fn shadow_camera_update_atomic(this: GPtr<u8>, atomic: GPtr<u8>) -> GPtr<u8> = thiscall 0x705C80 => unported;
    /// `CRealTimeShadowManager::ReInit()` (0x706870)
    fn rts_manager_reinit(this: GPtr<u8>) = thiscall 0x706870 => crate::mvpd_r1::rts_manager_reinit_port;
    /// `CShadowCamera::MakeGradientRaster()` (0x705D20)
    fn shadow_camera_make_gradient_raster(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x705D20 => unported;
}

use crate::bindings::set_center_o;
use crate::bindings::store_shadow_to_be_rendered as store_shadow_to_be_rendered_tex_o;
use sa_core::views::Vector;
use sa_core::views::RwRaster;
use sa_core::views::Physical;
use sa_stream::views::ColModel;
use sa_core::shared_globals::CAM_ENTITY;
use sa_world::globals::SHADOW_STRENGTH;
use sa_core::timer::FRAME_COUNTER;
use sa_core::shared_globals::NUM_LIGHTS;
use crate::globals::MAX_DISTANCE_PED_SHADOWS;
orig! {
    /// `CShadowCamera::Im2DRenderQuad` (0x705A20)
    #[allow(clippy::too_many_arguments)]
    fn im2d_render_quad_o(x1: u32, y1: u32, x2: u32, y2: u32, z: u32, recip_z: u32, uv: u32) -> u32 = cdecl 0x705A20 => crate::mvpd_r1::im2d_render_quad;
    /// `CShadowCamera::DrawOutlineBorder(const CRGBA&)` (0x705790)
    fn draw_outline_border_o(this: GPtr<u8>, colour: GPtr<u8>) -> GPtr<u8> = thiscall 0x705790 => ShadowCamera::draw_outline_border_port;
    /// `CShadowCamera::InvertRaster()` (0x705660)
    fn invert_raster_o(this: GPtr<u8>) = thiscall 0x705660 => ShadowCamera::invert_raster_port;
    /// `CShadowCamera::Update(RpClump*)` (0x705BF0)
    fn update_clump_o(this: GPtr<u8>, clump: GPtr<u8>) -> GPtr<u8> = thiscall 0x705BF0 => ShadowCamera::update_clump_port;
    /// `CShadowCamera::RasterResample(RwRaster*)` (0x706070)
    fn raster_resample_o(this: GPtr<u8>, r: GPtr<u8>) -> GPtr<u8> = thiscall 0x706070 => ShadowCamera::raster_resample_port;
    /// `CShadowCamera::RasterBlur(RwRaster*, int32)` (0x706170)
    fn raster_blur_o(this: GPtr<u8>, r: GPtr<u8>, passes: i32) -> GPtr<u8> = thiscall 0x706170 => ShadowCamera::raster_blur_port;
    /// `CShadowCamera::DrawBlurryRaster2(RwRaster*)` (0x706330)
    fn draw_blurry_raster2_o(this: GPtr<u8>, r: GPtr<u8>) -> GPtr<u8> = thiscall 0x706330 => ShadowCamera::draw_blurry_raster2_port;
    /// `CRealTimeShadow::Update()` (0x706600)
    fn rts_update_o(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x706600 => crate::views::RealTimeShadow::update_port;
    /// `CRealTimeShadow::GetShadowRwTexture()` (0x7059F0)
    fn get_shadow_rw_texture_o(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x7059F0 => RealTimeShadow::get_shadow_rw_texture_port;
    /// `CRealTimeShadow::DrawBorderAroundTexture(const CRGBA&)` (0x705A00)
    fn draw_border_around_texture_o(this: GPtr<u8>, c: GPtr<u8>) -> GPtr<u8> = thiscall 0x705A00 => RealTimeShadow::draw_border_around_texture_port;
    /// `CRealTimeShadow::SetLightProperties(float, float, bool)` (0x705900)
    fn set_light_properties_o(this: GPtr<u8>, angle: u32, unused: u32, set_light: u32) -> GPtr<u8> = thiscall 0x705900 => RealTimeShadow::set_light_properties_port;
    /// `CShadows::StoreRealTimeShadow(CPhysical*, 6 floats)` (0x707CA0)
    #[allow(clippy::too_many_arguments)]
    fn store_real_time_shadow_o(e: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32) = cdecl 0x707CA0 => crate::mvpd_r1::store_real_time_shadow;
}

/// `RwEngineInstance` (0xC97B24): its +0x18 is the Im2D near screen z.
fn near_screen_z() -> u32 {
    RW_ENGINE_INSTANCE.get().byte_add(0x18).cast::<u32>().read()
}

use sa_core::field::ptr_of as lp;

/// 1.0 (0x858624)
const K_ONE: u32 = 0x3F80_0000;
/// 0.5 (0x872670)
const K_HALF_A: u32 = 0x3F00_0000;
/// 0.5 (0x858B8C)
const K_HALF_B: u32 = 0x3F00_0000;

// ------------------------------------------------------------------ CShadowCamera -----------------

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::SetCenter(RwV3d* center)` (0x705590, thiscall, `ret 4`): the camera frame's
    /// modelling matrix (`[[this]+4]+0x10`) gets `pos = center`, then each component
    /// `pos.c += (camera farPlane (+0x84) * -0.5) * at.c` (f32 stores, x, y, z in turn);
    /// `RwMatrixUpdate`, `RwFrameUpdateObjects`, `RwFrameOrthoNormalize`. Returns the RwCamera.
    #[hook(addr = 0x705590, conv = thiscall, name = "CShadowCamera::SetCenter", this = "CShadowCamera", expect = "8B 54 24 04 53",
           route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "writes the shadow camera's RwFrame matrix (RW heap)")]
    pub fn set_center(self, center: GPtr<u8>) -> GPtr<u8> {
        let vector = Vector::from(center);
        let cam = self.rw_camera().read();
        let frame = rd::<GPtr<u8>>(cam, 4);
        let m = frame.byte_add(0x10);
        let pos = m.byte_add(0x30);
        wr::<u32>(pos, 0, vector.x().bits().read());
        wr::<u32>(pos, 4, vector.y().bits().read());
        wr::<u32>(pos, 8, vector.z().bits().read());
        for c in 0..3isize {
            let far = rd::<f32>(self.rw_camera().read(), 0x84);
            let v = x(far).fmul_m(k(0xBF00_0000)).fmul_m(rd::<f32>(m, 0x20 + c * 4)).fadd_m(rd::<f32>(pos, c * 4));
            wr::<f32>(pos, c * 4, v.to_f32());
        }
        rw_matrix_update(m);
        rw_frame_update_objects(frame);
        rw_frame_ortho_normalize(frame);
        self.rw_camera().read()
    }
}

/// One `RwIm2DVertex` (0x1C bytes): x, y, z, rhw, emissive colour, u, v.
type Vtx = [u32; 7];

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::InvertRaster()` (0x705660, thiscall): an untextured 4-vertex strip over the camera's
    /// frame buffer (`[cam+0x60]`; x 0 / width, y 0 / height from `fild`, z = Im2D near z, rhw =
    /// 1 / nearPlane (+0x80), colour 0xFFFFFFFF; u/v left unwritten by the original) drawn with
    /// z-test off (6,0), no raster (1,0), vertex alpha on (12,1), blend INVDESTCOLOR/ZERO (10,10)(11,1);
    /// then (6,1), (10,5), (11,6).
    #[hook(addr = 0x705660, conv = thiscall, name = "CShadowCamera::InvertRaster", this = "CShadowCamera", expect = "83 EC 74 8B 01",
           route = "L2", hazards = "uninit-locals",
           note = "the original leaves the vertices' u/v unwritten (stack garbage, untextured)")]
    pub fn invert_raster(self) {
        let cam = self.rw_camera().read();
        let fb = rd::<GPtr<u8>>(cam, 0x60);
        let w = X87::from_i32(rd::<i32>(fb, 0xC)).to_f32().to_bits();
        let h = X87::from_i32(rd::<i32>(fb, 0x10)).to_f32().to_bits();
        let r = x(rd::<f32>(cam, 0x80)).fdivr_m(k(K_ONE)).to_f32().to_bits();
        let z = near_screen_z();
        let mut v: [Vtx; 4] = [
            [0, 0, z, r, 0xFFFF_FFFF, 0, 0],
            [0, h, z, r, 0xFFFF_FFFF, 0, 0],
            [w, 0, z, r, 0xFFFF_FFFF, 0, 0],
            [w, h, z, r, 0xFFFF_FFFF, 0, 0],
        ];
        rs(6, 0);
        rs(1, 0);
        rs(0xC, 1);
        rs(0xA, 0xA);
        rs(0xB, 1);
        im2d_render_primitive(4, lp(&mut v), 4);
        rs(6, 1);
        rs(0xA, 5);
        rs(0xB, 6);
    }
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::DrawOutlineBorder(const CRGBA& colour)` (0x705790, thiscall, `ret 4`): a closed
    /// polyline (indices 0,1,2,3,0) around the frame buffer raster: corners (0,0), (w-1,0), (w-1,w-1),
    /// (0,w-1) — the original uses the width minus one for both axes —, z = Im2D near z, rhw =
    /// 1 / nearPlane, colour packed 0xAARRGGBB, u/v unwritten. Inside `RwCameraBeginUpdate`: (6,0),
    /// (12,0), (1,0), `RwIm2DRenderIndexedPrimitive(2, …, 4, …, 5)`, (6,1), (12,1), `RwCameraEndUpdate`.
    /// Returns the frame buffer raster.
    #[hook(addr = 0x705790, conv = thiscall, name = "CShadowCamera::DrawOutlineBorder", this = "CShadowCamera", expect = "81 EC 80 00 00 00",
           route = "L2", hazards = "uninit-locals",
           note = "the original leaves the vertices' u/v unwritten (stack garbage, untextured)")]
    pub fn draw_outline_border(self, colour: GPtr<u8>) -> GPtr<u8> {
        let cam = self.rw_camera().read();
        let fb = rd::<GPtr<u8>>(cam, 0x60);
        let wm1 = X87::from_i32(rd::<i32>(fb, 0xC)).fsub_m(k(K_ONE)).to_f32().to_bits();
        let z = near_screen_z();
        let r = x(rd::<f32>(cam, 0x80)).fdivr_m(k(K_ONE)).to_f32().to_bits();
        let c = colour.cast::<[u8; 4]>().read();
        let col = (u32::from(c[3]) << 24) | (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2]);
        let mut idx: [u16; 5] = [0, 1, 2, 3, 0];
        let mut v: [Vtx; 4] = [
            [0, 0, z, r, col, 0, 0],
            [wm1, 0, z, r, col, 0, 0],
            [wm1, wm1, z, r, col, 0, 0],
            [0, wm1, z, r, col, 0, 0],
        ];
        if !rw_camera_begin_update(cam).is_null() {
            rs(6, 0);
            rs(0xC, 0);
            rs(1, 0);
            im2d_render_indexed_primitive(2, lp(&mut v), 4, lp(&mut idx), 5);
            rs(6, 1);
            rs(0xC, 1);
            rw_camera_end_update(self.rw_camera().read());
        }
        fb
    }
}

#[hook]
impl RealTimeShadow {
    /// `CRealTimeShadow::SetLightProperties(float angle, float unused, bool setLight)` (0x705900, thiscall,
    /// `ret 0xC`): with the light's frame (`[[this+0x28]+4]`; NULL returns NULL),
    /// `RwFrameRotate(frame, (0,1,0), angle, REPLACE)` then `RwFrameRotate(frame, (1,0,0), -90, POSTCONCAT)`;
    /// with `setLight`, `m_Camera.SetLight(m_pLight)`. Returns the frame. The second float is ignored.
    #[hook(addr = 0x705900, conv = thiscall, name = "CRealTimeShadow::SetLightProperties", this = "CRealTimeShadow", expect = "83 EC 18 56 57",
           route = "L2", hazards = "heap-writes",
           note = "rotates the shadow light's RwFrame (RW heap)")]
    pub fn set_light_properties(self, angle: u32, _unused: u32, set_light: u32) -> GPtr<u8> {
        let mut x_axis: [u32; 3] = [K_ONE, 0, 0];
        let mut y_axis: [u32; 3] = [0, K_ONE, 0];
        let frame = rd::<GPtr<u8>>(self.light().read(), 4);
        if frame.is_null() {
            return GPtr::NULL;
        }
        rw_frame_rotate(frame, lp(&mut y_axis), f32::from_bits(angle), 0);
        rw_frame_rotate(frame, lp(&mut x_axis), f32::from_bits(0xC2B4_0000), 2);
        if set_light as u8 != 0 {
            shadow_camera_set_light(self.ptr().byte_add(8), self.light().read());
        }
        frame
    }
}

#[hook]
impl RealTimeShadow {
    /// `CRealTimeShadow::GetShadowRwTexture()` (0x7059F0, thiscall): `m_bBlurred` (+0x10) ?
    /// `m_pRwTexture` of the blurred camera (+0x18) : that of the main camera (+0xC).
    #[hook(addr = 0x7059F0, conv = thiscall, name = "CRealTimeShadow::GetShadowRwTexture", this = "CRealTimeShadow", expect = "8A 41 10 84 C0",
           route = "L2", hazards = "none")]
    pub fn get_shadow_rw_texture(self) -> GPtr<u8> {
        if self.blurred().read_raw() != 0 {
            self.blur_camera().rw_render_texture().read().into()
        } else {
            self.camera().rw_render_texture().read().into()
        }
    }
}

#[hook]
impl RealTimeShadow {
    /// `CRealTimeShadow::DrawBorderAroundTexture(const CRGBA&)` (0x705A00, thiscall, tail jumps):
    /// `DrawOutlineBorder` of the blurred camera (+0x14) when `m_bBlurred`, else of `m_Camera` (+8).
    #[hook(addr = 0x705A00, conv = thiscall, name = "CRealTimeShadow::DrawBorderAroundTexture", this = "CRealTimeShadow", expect = "8A 41 10 84 C0",
           route = "L2", hazards = "uninit-locals",
           note = "through DrawOutlineBorder (unwritten u/v)")]
    pub fn draw_border_around_texture(self, colour: GPtr<u8>) -> GPtr<u8> {
        if self.blurred().read_raw() != 0 {
            draw_outline_border_o(self.ptr().byte_add(0x14), colour)
        } else {
            draw_outline_border_o(self.ptr().byte_add(8), colour)
        }
    }
}

/// `CShadowCamera::Im2DRenderQuad(x1, y1, x2, y2, z, recipZ, uv)` (0x705A20, cdecl): a white
/// (0xFFFFFFFF) 4-vertex strip (`RwIm2DRenderPrimitive(4, …, 4)`): (x1,y1 | u,u), (x1,y2 | u,u+1),
/// (x2,y1 | u+1,u), (x2,y2 | u+1,u+1), each with z and rhw = recipZ; `u + 1` rounded to f32. Returns 1.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x705A20, conv = cdecl, name = "CShadowCamera::Im2DRenderQuad", expect = "83 EC 70 8B 4C 24 78",
       route = "L2", hazards = "none")]
pub fn im2d_render_quad(x1: u32, y1: u32, x2: u32, y2: u32, z: u32, recip_z: u32, uv: u32) -> u32 {
    let uv1 = x(f32::from_bits(uv)).fadd_m(k(K_ONE)).to_f32().to_bits();
    let c = 0xFFFF_FFFF;
    let mut v: [Vtx; 4] = [
        [x1, y1, z, recip_z, c, uv, uv],
        [x1, y2, z, recip_z, c, uv, uv1],
        [x2, y1, z, recip_z, c, uv1, uv],
        [x2, y2, z, recip_z, c, uv1, uv1],
    ];
    im2d_render_primitive(4, lp(&mut v), 4);
    1
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::Update(RpClump*)` (0x705BF0, thiscall, `ret 4`): `RwCameraClear(cam, {255,255,255,0},
    /// IMAGE|Z)`; inside `RwCameraBeginUpdate`: the first atomic's geometry flags (+8) are masked with
    /// 0xFFFFFF13 while `RpClumpForAllAtomics(clump, atomicQuickRender 0x705620, NULL)` runs, then restored;
    /// `InvertRaster()`, `RwCameraEndUpdate`. Returns the RwCamera.
    #[hook(addr = 0x705BF0, conv = thiscall, name = "CShadowCamera::Update-Clump", this = "CShadowCamera", expect = "51 B0 FF 56 88 44 24 04",
           route = "L2", hazards = "heap-writes",
           note = "masks and restores the first atomic's geometry flags (RW heap)")]
    pub fn update_clump(self, clump: GPtr<u8>) -> GPtr<u8> {
        let mut col: [u8; 4] = [0xFF, 0xFF, 0xFF, 0];
        rw_camera_clear(self.rw_camera().read(), lp(&mut col), 3);
        if !rw_camera_begin_update(self.rw_camera().read()).is_null() {
            let atomic = get_first_atomic(clump);
            let geom = rd::<GPtr<u8>>(atomic, 0x18);
            let flags = rd::<u32>(geom, 8);
            wr::<u32>(geom, 8, flags & 0xFFFF_FF13);
            rp_clump_for_all_atomics(clump, 0x705620, GPtr::<u8>::addr(GPtr::NULL) as u32);
            wr::<u32>(geom, 8, flags);
            invert_raster_o(self.into());
            rw_camera_end_update(self.rw_camera().read());
        }
        self.rw_camera().read()
    }
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::Update(RpAtomic*)` (0x705C80, thiscall, `ret 4`; FRONTIER-2 lane B): as the clump form, but the
    /// atomic's own geometry flags (+8) are masked with 0xFFFFFF03 while its render callback (+0x48) is set to
    /// `AtomicDefaultRenderCallBack` (0x7491C0) and that callback is called directly; the old callback is put back (null:
    /// the default). Returns the RwCamera.
    #[hook(addr = 0x705C80, conv = thiscall, name = "CShadowCamera::Update-Atomic", this = "CShadowCamera", expect = "51 B0 FF 53 88 44 24 04",
           route = "L2", hazards = "heap-writes",
           note = "masks and restores the atomic's geometry flags (RW heap)")]
    pub fn update_atomic(self, atomic: GPtr<u8>) -> GPtr<u8> {
        let mut col: [u8; 4] = [0xFF, 0xFF, 0xFF, 0];
        rw_camera_clear(self.rw_camera().read(), lp(&mut col), 3);
        if !rw_camera_begin_update(self.rw_camera().read()).is_null() {
            let geom = rd::<GPtr<u8>>(atomic, 0x18);
            let flags = rd::<u32>(geom, 8);
            wr::<u32>(geom, 8, flags & 0xFFFF_FF03);
            let cb = rd::<u32>(atomic, 0x48);
            wr::<u32>(atomic, 0x48, 0x7491C0);
            crate::bindings::atomic_default_render(atomic);
            wr::<u32>(atomic, 0x48, cb);
            if cb == 0 {
                wr::<u32>(atomic, 0x48, 0x7491C0);
            }
            wr::<u32>(geom, 8, flags);
            invert_raster_o(self.into());
            rw_camera_end_update(self.rw_camera().read());
        }
        self.rw_camera().read()
    }
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::RasterResample(RwRaster* src)` (0x706070, thiscall, `ret 4`): NULL without a camera.
    /// Inside `RwCameraBeginUpdate`: (10,2), (11,1), (6,0), (9,2), (1,src), `Im2DRenderQuad(0, 0, w, w,
    /// nearZ, 1/nearPlane, 0.5/w)` with w the frame buffer width as f32 (used for both axes), (6,1),
    /// (10,5), (11,6), `RwCameraEndUpdate`. Returns the frame buffer raster.
    #[hook(addr = 0x706070, conv = thiscall, name = "CShadowCamera::RasterResample", this = "CShadowCamera", expect = "83 EC 0C 56 8B F1",
           route = "L2", hazards = "none")]
    pub fn raster_resample(self, src: GPtr<u8>) -> GPtr<u8> {
        let cam = self.rw_camera().read();
        if cam.is_null() {
            return GPtr::NULL;
        }
        let fb = rd::<GPtr<u8>>(cam, 0x60);
        let w = X87::from_i32(rd::<i32>(fb, 0xC)).to_f32();
        let uv = x(k(K_HALF_A)).fdiv_m(w).to_f32().to_bits();
        let r = x(rd::<f32>(cam, 0x80)).fdivr_m(k(K_ONE)).to_f32().to_bits();
        if !rw_camera_begin_update(cam).is_null() {
            rs(0xA, 2);
            rs(0xB, 1);
            rs(6, 0);
            rs(9, 2);
            rs(1, src.addr() as u32);
            let wb = w.to_bits();
            im2d_render_quad_o(0, 0, wb, wb, near_screen_z(), r, uv);
            rs(6, 1);
            rs(0xA, 5);
            rs(0xB, 6);
            rw_camera_end_update(self.rw_camera().read());
        }
        fb
    }
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::RasterBlur(RwRaster* src, int32 passes)` (0x706170, thiscall, `ret 8`): NULL without
    /// a camera. With w = src width (f32) and r = 1/nearPlane, each pass: the camera renders `src` into
    /// its own frame buffer with uv offset `(0.5 + 0.5) * (1/w)` (blend state (10,2)(11,1)(6,0)(9,2)
    /// set on the first pass only), then the frame buffer is switched to `src` and the original buffer
    /// is drawn back with uv `(0.5 - 0.5) * (1/w)`; after the last pass's second quad (6,1)(10,5)(11,6)
    /// are restored. Each half only inside a successful `RwCameraBeginUpdate`. Quads are
    /// `(0, 0, w, w, nearZ, r, uv)`. The camera's frame buffer is restored; returns `src`.
    #[hook(addr = 0x706170, conv = thiscall, name = "CShadowCamera::RasterBlur", this = "CShadowCamera", expect = "83 EC 10 57 8B F9",
           unverified = "mvpd-render-1-r", route = "L2", hazards = "heap-writes",
           note = "switches the RwCamera frame buffer (+0x60) back and forth (RW heap)")]
    pub fn raster_blur(self, src: GPtr<u8>, passes: i32) -> GPtr<u8> {
        let rw_raster = RwRaster::from(src);
        let cam0 = self.rw_camera().read();
        if cam0.is_null() {
            return GPtr::NULL;
        }
        let w = X87::from_i32(rw_raster.width().read()).to_f32();
        let orig_fb = rd::<u32>(cam0, 0x60);
        let inv_w = x(k(K_ONE)).fdiv_m(w).to_f32();
        let r = x(rd::<f32>(cam0, 0x80)).fdivr_m(k(K_ONE)).to_f32().to_bits();
        let wb = w.to_bits();
        let mut i = 0i32;
        while i < passes {
            wr::<u32>(self.rw_camera().read(), 0x60, orig_fb);
            if !rw_camera_begin_update(self.rw_camera().read()).is_null() {
                if i == 0 {
                    rs(0xA, 2);
                    rs(0xB, 1);
                    rs(6, 0);
                    rs(9, 2);
                }
                rs(1, src.addr() as u32);
                let uv = x(k(K_HALF_A)).fadd_m(k(K_HALF_B)).fmul_m(inv_w).to_f32().to_bits();
                im2d_render_quad_o(0, 0, wb, wb, near_screen_z(), r, uv);
                rw_camera_end_update(self.rw_camera().read());
            }
            wr::<u32>(self.rw_camera().read(), 0x60, src.addr() as u32);
            if !rw_camera_begin_update(self.rw_camera().read()).is_null() {
                rs(1, orig_fb);
                let uv = x(k(K_HALF_A)).fsub_m(k(K_HALF_B)).fmul_m(inv_w).to_f32().to_bits();
                im2d_render_quad_o(0, 0, wb, wb, near_screen_z(), r, uv);
                if i == passes - 1 {
                    rs(6, 1);
                    rs(0xA, 5);
                    rs(0xB, 6);
                }
                rw_camera_end_update(self.rw_camera().read());
            }
            i += 1;
        }
        wr::<u32>(self.rw_camera().read(), 0x60, orig_fb);
        src
    }
}

#[hook]
impl ShadowCamera {
    /// `CShadowCamera::DrawBlurryRaster2(RwRaster* raster)` (0x706330, thiscall, `ret 4`): the camera's
    /// frame buffer is set to `raster`; inside `RwCameraBeginUpdate`: (10,1), (11,3), (6,0), (9,2),
    /// (1, original frame buffer), `Im2DRenderQuad(0, 0, w, w, nearZ, 1/nearPlane, 0)` (w = raster width,
    /// both axes), (6,1), (10,5), (11,6), `RwCameraEndUpdate`; the frame buffer is restored. Returns
    /// `raster`. The original keeps 1/nearPlane in its own argument slot (stack residue).
    #[hook(addr = 0x706330, conv = thiscall, name = "CShadowCamera::DrawBlurryRaster2", this = "CShadowCamera", expect = "51 53 8B 5C 24 0C",
           route = "L2", hazards = "heap-writes,stack-residue",
           note = "overwrites its argument slot with 1/nearPlane (f32); switches the RwCamera frame buffer")]
    pub fn draw_blurry_raster2(self, raster: GPtr<u8>) -> GPtr<u8> {
        let rw_raster = RwRaster::from(raster);
        let w = X87::from_i32(rw_raster.width().read()).to_f32().to_bits();
        let cam = self.rw_camera().read();
        let orig_fb = rd::<u32>(cam, 0x60);
        let r = x(rd::<f32>(cam, 0x80)).fdivr_m(k(K_ONE)).to_f32().to_bits();
        wr::<u32>(cam, 0x60, raster.addr() as u32);
        if !rw_camera_begin_update(self.rw_camera().read()).is_null() {
            rs(0xA, 1);
            rs(0xB, 3);
            rs(6, 0);
            rs(9, 2);
            rs(1, orig_fb);
            im2d_render_quad_o(0, 0, w, w, near_screen_z(), r, 0);
            rs(6, 1);
            rs(0xA, 5);
            rs(0xB, 6);
            rw_camera_end_update(self.rw_camera().read());
        }
        wr::<u32>(self.rw_camera().read(), 0x60, orig_fb);
        raster
    }
}

// ------------------------------------------------------------------ CRealTimeShadow ---------------

#[hook]
impl RealTimeShadow {
    /// `CRealTimeShadow::Update()` (0x706600, thiscall): for an atomic (`m_nRwObjectType` +0x24 == 1) or
    /// clump (2) owner object (`[[this]+0x18]`), `RwV3dTransformPoints(&m_vecCenter +0x3C,
    /// &m_BoundingSphere.center +0x2C, 1, &frame->modelling)`; `m_Camera.SetCenter(+0x3C)`;
    /// `m_Camera.Update(atomic | clump)`. The frame buffer raster then goes through
    /// `m_BlurCamera.RasterResample` (+0x14) when `m_bBlurred` (+0x10), the manager's `m_BlurCamera`
    /// (0xC40394) `RasterBlur(…, m_nBlurPasses +0x1C)` when passes > 0, and its `m_GradientCamera`
    /// (0xC4039C) `DrawBlurryRaster2` when `m_bDrawMoreBlur` (+0x20). Returns `GetShadowRwTexture()`.
    #[hook(addr = 0x706600, conv = thiscall, name = "CRealTimeShadow::Update", this = "CRealTimeShadow", expect = "56 8B F1 8B 46 24",
           route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "renders into the shadow cameras (RW heap state)")]
    pub fn update(self) -> GPtr<u8> {
        let ty = self.rw_object_type().read() as i32;
        if ty == 1 || ty == 2 {
            let obj = self.owner().get().rw_object().read();
            let frame = rd::<GPtr<u8>>(obj, 4);
            rw_v3d_transform_points(GPtr::<u8>::cast::<f32>(self.ptr().byte_add(0x3C)), GPtr::<u8>::cast::<f32>(self.ptr().byte_add(0x2C)), 1, frame.byte_add(0x10));
        }
        let camera = self.ptr().byte_add(8);
        set_center_o(camera, self.ptr().byte_add(0x3C));
        let ty = self.rw_object_type().read() as i32;
        if ty == 1 {
            shadow_camera_update_atomic(camera, self.owner().get().rw_object().read());
        } else if ty == 2 {
            update_clump_o(camera, self.owner().get().rw_object().read());
        }
        let mut r = rd::<GPtr<u8>>(rd::<GPtr<u8>>(camera, 0), 0x60);
        if self.blurred().read_raw() != 0 {
            r = raster_resample_o(self.ptr().byte_add(0x14), r);
        }
        let passes = self.blur_passes().read() as i32;
        if passes != 0 {
            r = raster_blur_o(g::<u8>(0xC40394), r, passes);
        }
        if self.draw_more_blur().read_raw() != 0 {
            draw_blurry_raster2_o(g::<u8>(0xC4039C), r);
        }
        if self.blurred().read_raw() != 0 {
            self.blur_camera().rw_render_texture().read().into()
        } else {
            self.camera().rw_render_texture().read().into()
        }
    }
}

#[hook]
impl RealTimeShadowManager {
    /// `CRealTimeShadowManager::Update()` (0x706AB0, thiscall): `ReInit()` when initialised (+0) and
    /// `m_bNeedsReinit` (+1), which is then cleared. For each of the 16 shadows (`m_apShadows` +4): with an
    /// owner, the intensity (+5, signed byte) goes up by 3 (max 100) when `m_bKeepAlive` (+4), else down
    /// by 3 (min 0). At 0 and initialised the owner's `m_pShadowData` (+0x134) and the owner are cleared;
    /// otherwise `shadow->Update()` and `CShadows::StoreRealTimeShadow(owner, ...)` with the current
    /// time-cycle shadow values (index `[0xB79FD0]`: 0xB79E90, 0xB79E50, 0xB79F90, 0xB79F50, 0xB79F10,
    /// 0xB79ED0). Finally every shadow's keep-alive flag is cleared.
    #[hook(addr = 0x706AB0, conv = thiscall, name = "CRealTimeShadowManager::Update", this = "CRealTimeShadowManager", expect = "51 53 57 8B F9",
           route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "writes the CRealTimeShadow objects (heap) and entities' +0x134")]
    pub fn update(self) {
        if (self.initialised().read() as u8) != 0 && (self.needs_reinit().read() as u8) != 0 {
            rts_manager_reinit(self.into());
            self.needs_reinit().write(0_i8);
        }
        for i in 0..16isize {
            let slot = self.ptr().byte_add(4 + i * 4);
            let s = slot.cast::<GPtr<u8>>().read();
            if rd::<u32>(s, 0) == 0 {
                continue;
            }
            let cur = i32::from(rd::<i8>(s, 5));
            let nv = if rd::<u8>(s, 4) != 0 {
                let v = cur + 3;
                if v < 100 { v } else { 100 }
            } else {
                let v = cur - 3;
                if v <= 0 { 0 } else { v }
            };
            wr::<u8>(s, 5, nv as u8);
            let s = slot.cast::<GPtr<u8>>().read();
            if rd::<u8>(s, 5) == 0 {
                if (self.initialised().read() as u8) != 0 {
                    let owner = rd::<GPtr<u8>>(s, 0);
                    wr::<u32>(owner, 0x134, 0);
                    wr::<u32>(s, 0, 0);
                }
                continue;
            }
            rts_update_o(s);
            let t = CURRENT_STORED_VALUE.ptr().cast::<i32>().read() as isize;
            let tc = |base: usize| g::<u32>(base).byte_add(t * 4).read();
            let (a7, a6, a5, a4, a3, a2) = (tc(0xB79ED0), tc(0xB79F10), tc(0xB79F50), tc(0xB79F90), tc(0xB79E50), tc(0xB79E90));
            let owner = rd::<GPtr<u8>>(slot.cast::<GPtr<u8>>().read(), 0);
            store_real_time_shadow_o(owner, a2, a3, a4, a5, a6, a7);
        }
        for i in 0..16isize {
            let s = self.ptr().byte_add(4 + i * 4).cast::<GPtr<u8>>().read();
            wr::<u8>(s, 4, 0);
        }
    }
}

/// `CShadowCamera::ReInit()` as `CRealTimeShadowManager::ReInit` inlines it for the `CShadowCamera` at `cam`
/// (`{RwCamera* +0, RwTexture* +4}`): `w` = the camera raster's (+0x60) width (+0xC); the camera's raster cleared,
/// the old raster destroyed (`RwRasterDestroy`), `RwRasterCreate(w, w, 0, rwRASTERTYPECAMERATEXTURE)` stored as the
/// camera's raster (the camera pointer read again) and set on the texture (`RwTextureSetRaster`).
fn shadow_camera_reinit_inline(cam: GPtr<u8>) {
    let camera = rd::<GPtr<u8>>(cam, 0);
    let raster = rd::<GPtr<u8>>(camera, 0x60);
    let w = rd::<u32>(raster, 0xC);
    wr::<u32>(camera, 0x60, 0);
    rw_raster_destroy(raster);
    let r = rw_raster_create(((w as i32) as u32) as i32, ((w as i32) as u32) as i32, 0, 5);
    wr::<GPtr<u8>>(rd::<GPtr<u8>>(cam, 0), 0x60, r);
    rw_texture_set_raster(rd::<GPtr<u8>>(cam, 4), r);
}

/// `CRealTimeShadowManager::ReInit()` (0x706870, thiscall), run by `Update` after a D3D device restore (the
/// restore callback 0x5BA120 sets +1, e.g. when the frame limiter toggles the present interval): for each of the 16
/// shadows (+4, no NULL check) its `m_camera` (+8) and `m_blurCamera` (+0x14), then the manager's `m_BlurCamera`
/// (+0x44) and `m_GradientCamera` (+0x4C) get new square rasters of their old width
/// ([`shadow_camera_reinit_inline`]); finally the tail jump into `m_GradientCamera.MakeGradientRaster()` (0x705D20).
#[hook(addr = 0x706870, conv = thiscall, name = "CRealTimeShadowManager::ReInit", this = "CRealTimeShadowManager", expect = "83 EC 08 53 55 56 57",
       route = "L3-only", hazards = "heap-writes",
       note = "recreates RW rasters after a device reset (frame limiter toggle in the display menu); no recording reaches it yet")]
pub fn rts_manager_reinit_port(this: GPtr<u8>) {
    for i in 0..16isize {
        let s = this.byte_add(4 + i * 4).cast::<GPtr<u8>>().read();
        shadow_camera_reinit_inline(s.byte_add(8));
        let s = this.byte_add(4 + i * 4).cast::<GPtr<u8>>().read();
        shadow_camera_reinit_inline(s.byte_add(0x14));
    }
    shadow_camera_reinit_inline(this.byte_add(0x44));
    shadow_camera_reinit_inline(this.byte_add(0x4C));
    shadow_camera_make_gradient_raster(this.byte_add(0x4C));
}

// ------------------------------------------------------------------ CShadows ----------------------

/// `CShadows::StoreShadowToBeRendered(uint8 type, RwTexture*, const CVector* pos, float frontX,
/// frontY, sideX, sideY, int16 intensity, uint8 r, g, b, float zDistance, bool drawOnWater, float
/// scale, CRealTimeShadow*, bool drawOnBuildings)` (0x707390, cdecl): while fewer than 48 are stored
/// (`ShadowsStoredToBeRendered`, u16 0xC403DC), fills the next `asShadowsStored` entry (0x34 bytes
/// at 0xC40430): pos +0, front/side +0xC..+0x18, zDistance +0x1C, scale +0x20, texture +0x24,
/// real-time shadow +0x28, intensity +0x2C, type +0x2E, rgb +0x2F..+0x31, flags +0x32 (bit 0
/// drawOnWater, bit 2 drawOnBuildings, the other bits kept except bit 1, cleared); count + 1.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x707390, conv = cdecl, name = "CShadows::StoreShadowToBeRendered-Texture", expect = "56 90 90 E9 EC 9F CF FF",
       unverified = "mvpd-render-1-r", route = "L2", hazards = "entry-protection-read",
       recs = "grove-walk", note = "entry is a SecuROM fragment jump (`nop nop jmp 0x401384`)")]
pub fn store_shadow_to_be_rendered_tex(ty: u32, tex: GPtr<u8>, pos: GPtr<u8>, fx: u32, fy: u32, sx: u32, sy: u32, intensity: u32, r: u32, gg: u32, b: u32, zd: u32, water: u32, scale: u32, rts: GPtr<u8>, bld: u32) {
    let n = SHADOWS_STORED_COUNT.get();
    if n >= 0x30 {
        return;
    }
    let e = Entity::from(g::<u8>(0xC40430).byte_add(n as isize * 0x34));
    e.ipl_index().write(ty as u8);
    e.references().bits().write(tex.addr() as u32);
    e.vtable().write(rd::<u32>(pos, 0));
    e.placement().posn().x().bits().write(rd::<u32>(pos, 4));
    e.placement().posn().y().bits().write(rd::<u32>(pos, 8));
    e.placement().posn().z().bits().write(fx);
    e.placement().heading().bits().write(fy);
    e.matrix().bits().write(sx);
    e.rw_object().bits().write(sy);
    e.scan_code().write(intensity as u16);
    e.area_code().write(r as u8);
    wr::<u8>(e.into(), 0x30, gg as u8);
    wr::<u8>(e.into(), 0x31, b as u8);
    e.flags().write(EntityFlags::from_bits_retain(zd));
    let fl = (((bld as u8) & 1) << 2) | (rd::<u8>(e.into(), 0x32) & 0xFA) | ((water as u8) & 1);
    wr::<u8>(e.into(), 0x32, fl);
    wr::<u32>(e.into(), 0x20, scale);
    e.streaming_link().bits().write(rts.addr() as u32);
    SHADOWS_STORED_COUNT.set(n + 1);
}

/// `CShadows::StoreRealTimeShadow(CPhysical*, float a2..a7)` (0x707CA0, cdecl): with shadow data
/// (+0x134): the position (matrix +0x30 or placement +4; a ped's (type 3) bone 0 position instead)
/// must be strictly closer (squared 2D distance to the camera, `fcomp` of the unrounded sum against
/// `[0xC4B6B0]`) and, unless it is the player ped, `TheCamera.IsSphereVisible(pos, 2.0)`. Strength:
/// the time-cycle shadow strength (i16 0xB7C4E8), faded by `1 - (d - h) / h` beyond h = 15.0 (0x8D5240)
/// * 0.5; then `ftol(intensity (+5) * 0.01 * strength)`. Border colour (0,0,0,255) around the shadow
/// texture; `SetLightProperties(deg(atan2(-sun.x, -sun.y)), -deg(atan2(-sun.y, -sun.z)), true)` with
/// the current sun vector (0xB7CA50 + 12 * index); the light frame's `at` normalised goes to
/// `CalcPedShadowValues`, which writes its results into this function's own argument slots (a4, a5,
/// a6, a7, a2, a3). The shadow is stored as type 3 at `pos - (a2, a3) * 2.5` (x, y), with
/// front/side `a4..a7 * 1.5`, intensity and rgb = strength, z distance 4.0, scale 1.0.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x707CA0, conv = cdecl, name = "CShadows::StoreRealTimeShadow", expect = "83 EC 18 55 8B 6C 24 20",
       route = "L2", hazards = "x87-transcendental,stack-residue",
       recs = "grove-walk",
       note = "FSQRT and FPATAN; the original writes temporaries (distance, colour, CalcPedShadowValues outputs) into its own argument slots")]
pub fn store_real_time_shadow(e: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32) {
    let physical = Physical::from(e);
    let rts = physical.shadow_data().read();
    if rts.is_null() {
        return;
    }
    let m = GPtr::<u8>::from(physical.matrix().read());
    let src = if m.is_null() { e.byte_add(4) } else { m.byte_add(0x30) };
    let mut pos: [f32; 3] = src.cast::<[f32; 3]>().read();
    if physical.info().kind().get() == 3 {
        ped_get_bone_position(e, lp(&mut pos), 0, 0);
    }
    let cm = CAM_ENTITY.get();
    let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
    let dy = x(pos[1]).fsub_m(rd::<f32>(cam, 4));
    let dy2 = dy.fmul(x(pos[1]).fsub_m(rd::<f32>(cam, 4)));
    let dx = x(pos[0]).fsub_m(rd::<f32>(cam, 0));
    let dx2 = dx.fmul(x(pos[0]).fsub_m(rd::<f32>(cam, 0)));
    let d2 = dy2.fadd(dx2);
    let d2f = d2.to_f32();
    if jp(d2, x(g::<f32>(0xC4B6B0).read()), 5) {
        return;
    }
    if e != find_player_ped(-1) && camera_is_sphere_visible(g::<u8>(0xB6F028), lp(&mut pos), f32::from_bits(0x4000_0000)) == 0 {
        return;
    }
    let d = x(d2f).fsqrt();
    let h = x(MAX_DISTANCE_PED_SHADOWS.get()).fmul_m(k(K_HALF_B));
    let strength: i16 = if !jp(d, h, 5) {
        SHADOW_STRENGTH.get() as i16
    } else {
        let s = i32::from(SHADOW_STRENGTH.ptr().cast::<i16>().read());
        let v = d.fsub(h).fdiv(h).fsubr_m(k(K_ONE)).fmul(X87::from_i32(s));
        v.ftol() as u32 as i16
    };
    let inten = i32::from(rd::<i8>(rts, 5));
    let st = X87::from_i32(inten).fmul_m(k(0x3C23_D70A)).fmul(X87::from_i32(i32::from(strength))).ftol() as u32;
    let tex = get_shadow_rw_texture_o(rts);
    let mut col: [u8; 4] = [0, 0, 0, 0xFF];
    draw_border_around_texture_o(rts, lp(&mut col));
    let t = CURRENT_STORED_VALUE.ptr().cast::<i32>().read() as isize;
    let sun = g::<f32>(0xB7CA50).byte_add(t * 12);
    let nx = x(sun.read()).fchs();
    let ny = x(sun.byte_add(4).read()).fchs();
    let nz = x(sun.byte_add(8).read()).fchs();
    let a_unused = ny.fpatan(nz).fmul_m(k(0x4265_2EE0)).fchs().to_f32().to_bits();
    let a_angle = nx.fpatan(ny).fmul_m(k(0x4265_2EE0)).to_f32().to_bits();
    let frame = set_light_properties_o(rts, a_angle, a_unused, 1);
    let mut dir: [u32; 3] = frame.byte_add(0x30).cast::<[u32; 3]>().read();
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut dir)));
    let (mut s2, mut s3, mut s4, mut s5, mut s6, mut s7) = (a2, a3, a4, a5, a6, a7);
    calc_ped_shadow_values(dir[0], dir[1], dir[2], lp(&mut s4), lp(&mut s5), lp(&mut s6), lp(&mut s7), lp(&mut s2), lp(&mut s3));
    pos[0] = x(f32::from_bits(s2)).fmul_m(k(0x4020_0000)).fsubr_m(pos[0]).to_f32();
    pos[1] = x(f32::from_bits(s3)).fmul_m(k(0x4020_0000)).fsubr_m(pos[1]).to_f32();
    let sc = |v: u32| x(f32::from_bits(v)).fmul_m(k(0x3FC0_0000)).to_f32().to_bits();
    let (p4, p5, p6, p7) = (sc(s4), sc(s5), sc(s6), sc(s7));
    store_shadow_to_be_rendered_tex_o(3, tex, lp(&mut pos), p4, p5, p6, p7, st, st, st, st, 0x4080_0000, 0, K_ONE, rts, 0);
}

use sa_world::bindings::placeable_allocate_matrix;
use crate::bindings::simple_transform_update_matrix;
orig! {
    /// `CEntity::GetBoundRect()` (vtable slot 0x24, thiscall, `CRect` through a hidden pointer)
    fn v_get_bound_rect(e: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CShadows::CastShadowEntityXY(CEntity*, 18 dwords)` (0x7086B0)
    #[allow(clippy::too_many_arguments)]
    fn cast_shadow_entity_xy(e: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32, a8: u32, a9: u32, a10: u32, a11: u32, a12: u32, a13: u32, a14: u32, a15: u32, a16: u32, a17: u32, a18: u32, a19: u32) = cdecl 0x7086B0 => unported;
    /// `CShadows::CastShadowEntityXYZ(CEntity*, CVector*, 13 dwords)` (0x70A040)
    #[allow(clippy::too_many_arguments)]
    fn cast_shadow_entity_xyz(e: GPtr<u8>, a6: u32, a7: u32, a8: u32, a9: u32, a10: u32, a11: u32, a12: u32, a13: u32, a14: u32, a15: u32, a16: u32, a17: u32, a18: u32, a19: u32) = cdecl 0x70A040 => unported;
}

/// The entity filter shared by the two `Cast*ShadowSectorList` walks: not yet scanned this pass
/// (`m_nScanCode` +0x2C against `CWorld::ms_nCurrentScanCode` 0xB7CD78, then set), `bUsesCollision`
/// (+0x1C bit 0) set, +0x1E bit 0 clear, area (+0x2F) the current one (0xB72914) or 13.
fn sector_entity_ok(e: GPtr<u8>) -> bool {
    sector_entity_ok_flags(e.into(), true)
}

/// [`sector_entity_ok`]; `test_1e` = the player walk's extra `+0x1E bit 0` exclusion (0x70A4B7), which
/// `CastShadowSectorList` (0x70A630) does not have.
fn sector_entity_ok_flags(e: Entity, test_1e: bool) -> bool {
    let sc = CURRENT_SCAN_CODE.get();
    if e.scan_code().read() == sc {
        return false;
    }
    e.scan_code().write(sc);
    if !e.flags().byte_intersects(EntityFlags::USES_COLLISION) || (test_1e && e.flags().byte_intersects(EntityFlags::DONT_CAST_SHADOWS_ON)) {
        return false;
    }
    let area = e.area_code().read();
    u32::from(area) == g::<u32>(0xB72914).read() || area == 0xD
}

/// The bound-rect and height filter of the two walks: rect from `GetBoundRect`; `minX < right`,
/// `maxX > left`, `minY < bottom'` (+4), `maxY > top'` (+0xC) as the original compares them; then
/// `colModel.max.z + z > pos.z - zDistance` and `colModel.min.z + z < pos.z` (model info
/// `ms_modelInfoPtrs` 0xA9B0C8, col model +0x14, box min z +8, max z +0x14).
fn sector_bounds_ok(e: Entity, a: &[u32; 20]) -> bool {
    let mut rect = [0f32; 4];
    v_get_bound_rect(e.into(), lp(&mut rect));
    let f = |i: usize| f32::from_bits(a[i]);
    if jp(x(f(2)), x(rect[2]), 5) || jne_(x(f(4)), x(rect[0])) || jp(x(f(3)), x(rect[1]), 5) || jne_(x(f(5)), x(rect[3])) {
        return false;
    }
    let m = e.matrix().get();
    let epos = if m.is_null() { e.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    let mi = BaseModelInfo::from(g::<GPtr<u8>>(0xA9B0C8).wrapping_index(i32::from(e.model_index().read() as i16)).read());
    let col = mi.col_model().read();
    let pos = GPtr::<u8>::from_addr(a[6] as usize);
    let lo = x(rd::<f32>(pos, 8)).fsub_m(f(15));
    let hi = x(rd::<f32>(col.into(), 0x14)).fadd_m(rd::<f32>(epos, 8));
    if jne_(hi, lo) {
        return false;
    }
    let m = e.matrix().get();
    let epos = if m.is_null() { e.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    !jp(x(rd::<f32>(col.into(), 8)).fadd_m(rd::<f32>(epos, 8)), x(rd::<f32>(pos, 8)), 5)
}

use sa_math::fpu::le_or_nan as jne_;

/// `CShadows::CastPlayerShadowSectorList(CPtrListSingleLink&, float minX, minY, maxX, maxY, CVector*
/// pos, 13 more dwords)` (0x70A470, cdecl): for each entity of the list passing the sector filter
/// whose matrix (allocated and updated when missing) has `at.z > 0.97` (0x872724) and whose bounds
/// pass, `CastShadowEntityXY(entity, a2..a19)`. The walk keeps the next node in its own first
/// argument slot.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x70A470, conv = cdecl, name = "CShadows::CastPlayerShadowSectorList<CPtrListSingleLink<CPhysical*>>", expect = "8B 44 24 04 8B 00",
       unverified = "mvpd-render-1-r", route = "L2", hazards = "stack-residue,heap-writes",
       recs = "grove-walk", note = "next-node pointer kept in its own argument slot; entity scan codes; may allocate entity matrices")]
pub fn cast_player_shadow_sector_list(list: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32, a8: u32, a9: u32, a10: u32, a11: u32, a12: u32, a13: u32, a14: u32, a15: u32, a16: u32, a17: u32, a18: u32, a19: u32) {
    let a = [0, 0, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19];
    let mut node = rd::<GPtr<u8>>(list, 0);
    while !node.is_null() {
        let e = Entity::from(rd::<GPtr<u8>>(node, 0));
        node = rd::<GPtr<u8>>(node, 4);
        if !sector_entity_ok(e.into()) {
            continue;
        }
        if !e.matrix().is_some() {
            placeable_allocate_matrix(e.into());
            simple_transform_update_matrix(e.ptr().byte_add(4), e.matrix().get().into());
        }
        if jne_(x(e.matrix().get().up().z().read()), x(k(0x3F78_51EC))) {
            continue;
        }
        if !sector_bounds_ok(e, &a) {
            continue;
        }
        cast_shadow_entity_xy(e.into(), a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19);
    }
}

/// `CShadows::CastShadowSectorList(CPtrListSingleLink&, float minX, minY, maxX, maxY, CVector* pos, 13 more
/// dwords)` (0x70A630, cdecl): the body of [`cast_player_shadow_sector_list`] without the `+0x1E bit 0` exclusion
/// (the two walks differ only there; INTRO-2: the intro's cars cast shadows over the other entities).
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x70A630, conv = cdecl, name = "CShadows::CastShadowSectorList<CPtrListSingleLink<CPhysical*>>", expect = "8B 44 24 04 8B 00",
       route = "L2", hazards = "stack-residue,heap-writes",
       recs = "intro", note = "next-node pointer kept in its own argument slot; entity scan codes; may allocate entity matrices")]
pub fn cast_shadow_sector_list(list: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32, a8: u32, a9: u32, a10: u32, a11: u32, a12: u32, a13: u32, a14: u32, a15: u32, a16: u32, a17: u32, a18: u32, a19: u32) {
    let a = [0, 0, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19];
    let mut node = rd::<GPtr<u8>>(list, 0);
    while !node.is_null() {
        let e = Entity::from(rd::<GPtr<u8>>(node, 0));
        node = rd::<GPtr<u8>>(node, 4);
        if !sector_entity_ok_flags(e, false) {
            continue;
        }
        if !e.matrix().is_some() {
            placeable_allocate_matrix(e.into());
            simple_transform_update_matrix(e.ptr().byte_add(4), e.matrix().get().into());
        }
        if jne_(x(e.matrix().get().up().z().read()), x(k(0x3F78_51EC))) {
            continue;
        }
        if !sector_bounds_ok(e, &a) {
            continue;
        }
        cast_shadow_entity_xy(e.into(), a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19);
    }
}

/// `CShadows::CastRealTimeShadowSectorList(CPtrListSingleLink&, float minX, minY, maxX, maxY, CVector*
/// pos, 13 more dwords)` (0x70A7E0, cdecl): as `CastPlayerShadowSectorList` without the matrix and
/// upright tests, calling `CastShadowEntityXYZ(entity, pos, a7..a19)`.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x70A7E0, conv = cdecl, name = "CShadows::CastRealTimeShadowSectorList<CPtrListSingleLink<CPhysical*>>", expect = "8B 44 24 04 8B 00",
       unverified = "mvpd-render-1-r", route = "L2", hazards = "stack-residue,heap-writes",
       recs = "grove-walk", note = "next-node pointer kept in its own argument slot; entity scan codes")]
pub fn cast_real_time_shadow_sector_list(list: GPtr<u8>, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32, a8: u32, a9: u32, a10: u32, a11: u32, a12: u32, a13: u32, a14: u32, a15: u32, a16: u32, a17: u32, a18: u32, a19: u32) {
    let a = [0, 0, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19];
    let mut node = rd::<GPtr<u8>>(list, 0);
    while !node.is_null() {
        let e = rd::<GPtr<u8>>(node, 0);
        node = rd::<GPtr<u8>>(node, 4);
        if !sector_entity_ok(e) || !sector_bounds_ok(e.into(), &a) {
            continue;
        }
        cast_shadow_entity_xyz(e, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16, a17, a18, a19);
    }
}

use sa_world::bindings::fire_manager_start_fire;
use crate::bindings::store_static_shadow as store_static_shadow_o;
orig! {
    /// `CStaticShadow::Free()` (0x707670)
    fn static_shadow_free(this: GPtr<u8>) = thiscall 0x707670 => unported;
    /// `CShadows::GeneratePolysForStaticShadow(int16 index)` (0x70B730; the index pushed as a dword)
    fn generate_polys_for_static_shadow(i: u32) = cdecl 0x70B730 => unported;
}

/// `CShadows::aStaticShadows` (48 × 0x40 at 0xC4A030).
const STATIC_SHADOWS: usize = 0xC4A030;
/// `CShadows::aPermanentShadows` (48 × 0x38 at 0xC4AC30).
const PERM_SHADOWS: usize = 0xC4AC30;
/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;

/// `CShadows::StoreStaticShadow(uint32 id, uint8 type, RwTexture*, const CVector* pos, float frontX,
/// frontY, sideX, sideY, int16 intensity, uint8 r, g, b, float zDistance, float scale, float
/// drawDistance, bool temporary, float upDistance)` (0x70BA00, cdecl, bool in AL). With d² the squared
/// 2D distance to the camera (stored as f32 into the `pos` argument slot): beyond `drawDistance²`
/// (`dd² <= d²` or unordered) returns true unless `drawDistance == 0`; with `dd² > d²` and `dd != 0`
/// the intensity and colour fade by `1 - (sqrt(d²) - 0.75 dd) * (4 / dd)` once past `0.75 dd`
/// (results written back into the argument slots). An existing entry with this id and polys is
/// refreshed (texture, type, colour, intensity, z distance, scale, temporary, time, +0x3A = 1;
/// returns true) when |dx|,|dy| < upDistance — or, failing that, |dx|,|dy| < 0.05 and |dz| < 2.0 — and
/// front/side are equal; otherwise it is freed and rebuilt in place. A new entry takes the first slot
/// without polys (none: true), is filled and `GeneratePolysForStaticShadow(index)`; returns whether it
/// got polys.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x70BA00, conv = cdecl, name = "CShadows::StoreStaticShadow", expect = "E9 F5 64 CF FF 85 C0",
       unverified = "mvpd-render-1-r", route = "L2", hazards = "x87-transcendental,stack-residue,entry-protection-read,ax-al-return",
       recs = "grove-walk",
       note = "entry is a SecuROM fragment jump (reads TheCamera.m_pMat); FSQRT; writes d2 and the faded intensity/colours into its own argument slots; bool in AL")]
pub fn store_static_shadow(id: u32, ty: u32, tex: u32, pos: GPtr<u8>, fx: u32, fy: u32, sx: u32, sy: u32, intensity: u32, r: u32, gg: u32, b: u32, zd: u32, scale: u32, dd: u32, temp: u32, up: u32) -> u8 {
    let vector = Vector::from(pos);
    let (mut intensity, mut r, mut gg, mut b) = (intensity, r, gg, b);
    let cm = CAM_ENTITY.get();
    let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
    let dy = x(vector.y().read()).fsub_m(rd::<f32>(cam, 4));
    let dy2 = dy.fmul(x(vector.y().read()).fsub_m(rd::<f32>(cam, 4)));
    let dx = x(vector.x().read()).fsub_m(rd::<f32>(cam, 0));
    let d2 = dy2.fadd(dx.fmul(x(vector.x().read()).fsub_m(rd::<f32>(cam, 0)))).to_f32();
    let ddf = f32::from_bits(dd);
    let near = !x(ddf).fmul_m(ddf).fcom(x(d2)).test_any(0x41);
    let dd_zero = !x(ddf).fcom(X87::zero()).test_parity(0x44);
    if !near {
        if !dd_zero {
            return 1;
        }
    } else if !dd_zero {
        let d = x(d2).fsqrt();
        let h = x(ddf).fmul_m(k(0x3F40_0000));
        if jp(d, h, 5) {
            let f = d.fsub(h).fmul(x(k(0x4080_0000)).fdiv_m(ddf)).fsubr_m(k(K_ONE));
            intensity = X87::from_i32(i32::from(intensity as u16 as i16)).fmul(f).ftol() as u32;
            let nr = X87::from_i32(i32::from(r as u8)).fmul(f).ftol() as u8;
            r = (r & !0xFF) | u32::from(nr);
            let ng = X87::from_i32(i32::from(gg as u8)).fmul(f).ftol() as u8;
            gg = (gg & !0xFF) | u32::from(ng);
            let nb = X87::from_i32(i32::from(b as u8)).fmul(f).ftol() as u8;
            b = (b & !0xFF) | u32::from(nb);
        }
    }
    let ent = |i: i16| g::<u8>(STATIC_SHADOWS).byte_add(isize::from(i) * 0x40);
    let mut idx: i16 = 0;
    let mut found = false;
    while idx < 0x30 {
        let e = Entity::from(ent(idx));
        if e.vtable().read() == id && rd::<u32>(e.into(), 4) != 0 {
            found = true;
            break;
        }
        idx += 1;
    }
    if found {
        let e = Entity::from(ent(idx));
        let upf = f32::from_bits(up);
        let adx = x(vector.x().read()).fsub_m(e.placement().posn().z().read()).fabs();
        let mut same_spot = false;
        if !jp(adx, x(upf), 5) {
            let ady = x(vector.y().read()).fsub_m(e.placement().heading().read()).fabs();
            same_spot = !ady.fcom(x(upf)).test_parity(5);
        }
        if !same_spot {
            let k05 = x(k(0x3D4C_CCCD));
            let ok = !jp(adx, k05, 5)
                && !jp(x(vector.y().read()).fsub_m(e.placement().heading().read()).fabs(), k05, 5)
                && !jp(x(vector.z().read()).fsub_m(rd::<f32>(e.into(), 0x14)).fabs(), x(k(0x4000_0000)), 5)
                && !jp(x(f32::from_bits(fx)), x(rd::<f32>(e.into(), 0x18)), 0x44)
                && !jp(x(f32::from_bits(fy)), x(rd::<f32>(e.into(), 0x1C)), 0x44)
                && !jp(x(f32::from_bits(sx)), x(rd::<f32>(e.into(), 0x20)), 0x44)
                && !jp(x(f32::from_bits(sy)), x(rd::<f32>(e.into(), 0x24)), 0x44);
            if !ok {
                static_shadow_free(e.into());
                return store_new_static(idx, id, ty, tex, pos, fx, fy, sx, sy, intensity, r, gg, b, zd, scale, temp);
            }
        }
        e.lod_index().write(tex as i32);
        wr::<u8>(e.into(), 0x36, ty as u8);
        wr::<u8>(e.into(), 0x37, r as u8);
        wr::<u16>(e.into(), 0x34, intensity as u16);
        wr::<u8>(e.into(), 0x39, b as u8);
        wr::<u8>(e.into(), 0x38, gg as u8);
        wr::<u32>(e.into(), 0x2C, scale);
        wr::<u32>(e.into(), 0x28, zd);
        wr::<u32>(e.into(), 8, g::<u32>(TIME_MS).read());
        wr::<u8>(e.into(), 0x3A, 1);
        wr::<u8>(e.into(), 0x3C, temp as u8);
        return 1;
    }
    idx = 0;
    while idx < 0x30 && rd::<u32>(ent(idx), 4) != 0 {
        idx += 1;
    }
    if idx == 0x30 {
        return 1;
    }
    store_new_static(idx, id, ty, tex, pos, fx, fy, sx, sy, intensity, r, gg, b, zd, scale, temp)
}

/// The fill-and-generate tail of `StoreStaticShadow` (0x70BB71).
#[allow(clippy::too_many_arguments)]
fn store_new_static(idx: i16, id: u32, ty: u32, tex: u32, pos: GPtr<u8>, fx: u32, fy: u32, sx: u32, sy: u32, intensity: u32, r: u32, gg: u32, b: u32, zd: u32, scale: u32, temp: u32) -> u8 {
    let e = Entity::from(g::<u8>(STATIC_SHADOWS).byte_add(isize::from(idx) * 0x40));
    wr::<u8>(e.into(), 0x36, ty as u8);
    e.lod_index().write(tex as i32);
    wr::<u16>(e.into(), 0x34, intensity as u16);
    wr::<u8>(e.into(), 0x37, r as u8);
    wr::<u8>(e.into(), 0x38, gg as u8);
    wr::<u8>(e.into(), 0x39, b as u8);
    e.streaming_link().bits().write(zd);
    wr::<u32>(e.into(), 0x2C, scale);
    e.vtable().write(id);
    e.placement().posn().z().bits().write(rd::<u32>(pos, 0));
    e.placement().heading().bits().write(rd::<u32>(pos, 4));
    e.matrix().bits().write(rd::<u32>(pos, 8));
    e.rw_object().bits().write(fx);
    e.flags().write(EntityFlags::from_bits_retain(fy));
    wr::<u32>(e.into(), 0x20, sx);
    e.references().bits().write(sy);
    wr::<u8>(e.into(), 0x3A, 1);
    wr::<u8>(e.into(), 0x3C, temp as u8);
    e.placement().posn().y().bits().write(g::<u32>(TIME_MS).read());
    generate_polys_for_static_shadow(idx as u16 as u32);
    u8::from(e.placement().posn().x().bits().read() != 0)
}

/// `fild dword` of an unsigned value as MSVC does it: `fild`, plus 2^32 (0x858C54) when negative.
fn fild_u32(v: u32) -> X87 {
    let r = X87::from_i32(v as i32);
    if (v as i32) < 0 { r.fadd_m(k(0x4F80_0000)) } else { r }
}

/// `CShadows::UpdatePermanentShadows()` (0x70C950): every permanent shadow with a type (+0x32): expired
/// (`now - created (+0x24) >= lifetime (+0x28)`, unsigned) → type 0; else re-stored with
/// `StoreStaticShadow(id = its address, type, texture +0x2C, pos +0, front/side +0xC..+0x18,
/// intensity +0x30, rgb +0x33..+0x35, zDistance +0x1C, 1.0, 40.0, false, 0)` — in the last quarter of
/// its life the intensity (signed) and colours scaled by `1 - (elapsed - 3/4 life) / (life / 4)`
/// (unsigned conversions) — and dropped (type 0) when that fails, unless type 8. Every fourth frame
/// (`CTimer::m_FrameCounter & 3 == 0`) each type-5 shadow becomes type 6 (now, 2000 ms) and sets fire
/// (`gFireManager.StartFire(pos, 1.8, 0, NULL, 2000, 0, 1)`, the target becomes type 7) to the nearest
/// type 4/8 shadow closer than 3.0, then to the nearest one on the opposite side (dot of the 2D
/// directions < 0); finally type 7 → 5.
#[hook(addr = 0x70C950, conv = cdecl, name = "CShadows::UpdatePermanentShadows", expect = "83 EC 08 53 55",
       route = "L2", hazards = "x87-transcendental",
       recs = "grove-walk", note = "FSQRT distances (gasoline trail fire spread)")]
pub fn update_permanent_shadows() {
    for i in 0..48isize {
        let b = g::<u8>(PERM_SHADOWS).byte_add(i * 0x38);
        let ty = rd::<u8>(b, 0x32);
        if ty == 0 {
            continue;
        }
        let elapsed = g::<u32>(TIME_MS).read().wrapping_sub(rd::<u32>(b, 0x24));
        let life = rd::<u32>(b, 0x28);
        if elapsed >= life {
            wr::<u8>(b, 0x32, 0);
            continue;
        }
        let q3 = life.wrapping_mul(3) >> 2;
        let (inten, r, gg, bb) = if elapsed < q3 {
            (u32::from(rd::<u16>(b, 0x30)), u32::from(rd::<u8>(b, 0x33)), u32::from(rd::<u8>(b, 0x34)), u32::from(rd::<u8>(b, 0x35)))
        } else {
            let f = fild_u32(elapsed - q3).fdiv(fild_u32(life >> 2)).fsubr_m(k(K_ONE));
            let nb = X87::from_i32(i32::from(rd::<u8>(b, 0x35))).fmul(f).ftol() as u32;
            let ng = X87::from_i32(i32::from(rd::<u8>(b, 0x34))).fmul(f).ftol() as u32;
            let nr = X87::from_i32(i32::from(rd::<u8>(b, 0x33))).fmul(f).ftol() as u32;
            let ni = X87::from_i32(i32::from(rd::<i16>(b, 0x30))).fmul(f).ftol() as u32;
            (ni, nr, ng, nb)
        };
        let ok = store_static_shadow_o(
            b.addr() as u32, u32::from(ty), rd::<u32>(b, 0x2C), b, f32::from_bits(rd::<u32>(b, 0xC)).to_bits(), f32::from_bits(rd::<u32>(b, 0x10)).to_bits(), f32::from_bits(rd::<u32>(b, 0x14)).to_bits(), f32::from_bits(rd::<u32>(b, 0x18)).to_bits(),
            inten, r, gg, bb, f32::from_bits(rd::<u32>(b, 0x1C)).to_bits(), f32::from_bits(K_ONE).to_bits(), f32::from_bits(0x4220_0000).to_bits(), 0, f32::from_bits(0).to_bits(),
        );
        if ok == 0 && rd::<u8>(b, 0x32) != 8 {
            wr::<u8>(b, 0x32, 0);
        }
    }
    if FRAME_COUNTER.get() & 3 != 0 {
        return;
    }
    let ent = |i: isize| g::<u8>(PERM_SHADOWS).byte_add(i * 0x38);
    let dist = |a: GPtr<u8>, c: GPtr<u8>| {
        let dx = x(rd::<f32>(a, 0)).fsub_m(rd::<f32>(c, 0));
        let dy = x(rd::<f32>(a, 4)).fsub_m(rd::<f32>(c, 4));
        let dz = x(rd::<f32>(a, 8)).fsub_m(rd::<f32>(c, 8));
        dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt()
    };
    let fire = |j: isize| {
        let p = ent(j);
        wr::<u8>(p, 0x32, 7);
        fire_manager_start_fire(FIRE_MANAGER.ptr().cast(), sa_math::vector::CVector::new(f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8))), f32::from_bits(0x3FE6_6666), 0, GPtr::<u8>::addr(GPtr::NULL) as u32, 2000, 0, 1);
    };
    for j in 0..48isize {
        let bj = ent(j);
        if rd::<u8>(bj, 0x32) != 5 {
            continue;
        }
        wr::<u8>(bj, 0x32, 6);
        wr::<u32>(bj, 0x24, g::<u32>(TIME_MS).read());
        wr::<u32>(bj, 0x28, 2000);
        let mut best = k(0x4040_0000);
        let mut sel: isize = -1;
        for kk in 0..48isize {
            let bk = ent(kk);
            let t = rd::<u8>(bk, 0x32);
            if t != 4 && t != 8 {
                continue;
            }
            let d = dist(bj, bk);
            if !jp(d, x(best), 5) {
                best = d.to_f32();
                sel = kk;
            }
        }
        if sel < 0 {
            continue;
        }
        let bs = ent(sel);
        fire(sel);
        let ddx = x(rd::<f32>(bs, 0)).fsub_m(rd::<f32>(bj, 0));
        let ddy = x(rd::<f32>(bs, 4)).fsub_m(rd::<f32>(bj, 4));
        let mut best = x(k(0x4040_0000));
        let mut sel: isize = -1;
        for kk in 0..48isize {
            let bk = ent(kk);
            let t = rd::<u8>(bk, 0x32);
            if t != 4 && t != 8 {
                continue;
            }
            let d = dist(bj, bk);
            let df = d.to_f32();
            if jp(d, best, 5) {
                continue;
            }
            let dot = x(rd::<f32>(bk, 4)).fsub_m(rd::<f32>(bj, 4)).fmul(ddy).fadd(x(rd::<f32>(bk, 0)).fsub_m(rd::<f32>(bj, 0)).fmul(ddx));
            if jp(dot, X87::zero(), 5) {
                continue;
            }
            sel = kk;
            best = x(df);
        }
        if sel >= 0 {
            fire(sel);
        }
    }
    for j in 0..48isize {
        if rd::<u8>(ent(j), 0x32) == 7 {
            wr::<u8>(ent(j), 0x32, 5);
        }
    }
}

use sa_core::bindings::find_player_vehicle;
use sa_world::bindings::world_clear_scan_codes;
use sa_world::bindings::crt_floor;
use crate::bindings::cast_player_shadow_sector_list as cast_player_shadow_sector_list_o;

/// One sector bound of `GeneratePolysForStaticShadow`: `v * 0.02 + 60` (f32 kept, the original stores
/// it into its own argument slot), `ftol(floor(v as double))`; when that passes `test` (> 0 for the
/// minimum, < 119 for the maximum) the bound is recomputed from the stored f32.
fn sector_bound(v: f32, is_max: bool) -> i32 {
    let s = x(v).fmul_m(k(0x3CA3_D70A)).fadd_m(k(0x4270_0000));
    let first = X87::from_f64_exact(crt_floor(s.to_f64())).ftol() as u32 as i32;
    let pass = if is_max { first < 0x77 } else { first > 0 };
    if pass {
        X87::from_f64_exact(crt_floor(f64::from(s.to_f32()))).ftol() as u32 as i32
    } else if is_max {
        0x77
    } else {
        0
    }
}

/// `CShadows::GeneratePolysForStaticShadow(int16 index)` (0x70B730, cdecl): the static shadow's
/// rectangle is `pos ± (|frontX| + |sideX|, |frontY| + |sideY|)` (rounded to f32); its sector range
/// (`floor(v / 50 + 60)` through `sector_bound`, clamped to 0..119) gets a new scan code
/// (`CWorld::ClearScanCodes` and 1 on wrap), and every sector's building list
/// (`CWorld::ms_aSectors` 0xB7D0B8 + 8 * (y * 120 + x)) goes to `CastPlayerShadowSectorList(list,
/// minX, minY, maxX, maxY, &pos, front/side, 0, 0, 0, 0, zDistance, scale, &polys (+4), +0x3D, 0)`.
#[hook(addr = 0x70B730, conv = cdecl, name = "CShadows::GeneratePolysForStaticShadow", expect = "83 EC 2C 53 55",
       route = "L2", hazards = "stack-residue",
       recs = "grove-walk", note = "keeps sector temporaries in its own argument slot")]
pub fn generate_polys_for_static_shadow_port(index: u32) {
    let e = Entity::from(g::<u8>(STATIC_SHADOWS).byte_add(isize::from(index as u16 as i16) * 0x40));
    let mut pos: [u32; 3] = e.ptr().byte_add(0xC).cast::<[u32; 3]>().read();
    let ax = x(rd::<f32>(e.into(), 0x20)).fabs().fadd(x(rd::<f32>(e.into(), 0x18)).fabs());
    let ay = x(rd::<f32>(e.into(), 0x24)).fabs().fadd(x(rd::<f32>(e.into(), 0x1C)).fabs());
    let px = f32::from_bits(pos[0]);
    let py = f32::from_bits(pos[1]);
    let min_x = x(px).fsub(ax).to_f32();
    let max_x = x(px).fadd(ax).to_f32();
    let min_y = x(py).fsub(ay).to_f32();
    let max_y = x(py).fadd(ay).to_f32();
    let x0 = sector_bound(min_x, false);
    let y0 = sector_bound(min_y, false);
    let x1 = sector_bound(max_x, true);
    let y1 = sector_bound(max_y, true);
    let sc = CURRENT_SCAN_CODE.ptr();
    if sc.read() == 0xFFFF {
        world_clear_scan_codes();
        sc.write(1);
    } else {
        sc.write(sc.read().wrapping_add(1));
    }
    let mut y = y0;
    while y <= y1 {
        let cy = if y <= 0 { 0 } else { y.min(0x77) };
        let mut xx = x0;
        while xx <= x1 {
            let cx = if xx <= 0 { 0 } else { xx.min(0x77) };
            let list = g::<u8>(0xB7D0B8).byte_add(((cy * 0x78 + cx) * 8) as isize);
            cast_player_shadow_sector_list_o(
                list, min_x.to_bits(), min_y.to_bits(), max_x.to_bits(), max_y.to_bits(), lp(&mut pos).addr() as u32,
                e.rw_object().bits().read(), e.flags().read().bits(), rd::<u32>(e.into(), 0x20), e.references().bits().read(), 0, 0, 0, 0,
                e.streaming_link().bits().read(), rd::<u32>(e.into(), 0x2C), e.ptr().byte_add(4).addr() as u32, e.ptr().byte_add(0x3D).addr() as u32, 0,
            );
            xx += 1;
        }
        y += 1;
    }
}

/// `CShadows::StoreCarLightShadow(CVehicle*, int32 id, RwTexture*, CVector* pos, float frontX, frontY,
/// sideX, sideY, uint8 r, g, b, float maxViewAngle)` (0x70C500, cdecl). `forced` = the active camera's
/// mode is 1 or 0x25, or [0xB5F851]. Squared 2D camera distance (kept in the `pos` argument slot):
/// beyond 729 only when forced; unforced, `(pos - cam) · camera front (0xB6F104/0xB6F108)` must
/// exceed `-maxViewAngle`. Unforced and at least 20.25 away the colours fade by
/// `1 - (dist - 18) / 9` (written back into the argument slots). A vehicle slower than 0.4 per frame
/// (`|moveSpeed| * timeStep`) that is not the player's gets a static shadow (`StoreStaticShadow(veh +
/// id, 2, tex, pos, …, 0x80, r, g, b, 6.0, 1.0, 0, false, 0.4)`), otherwise a per-frame one
/// (`StoreShadowToBeRendered(2, tex, pos, …, 0x80, r, g, b, 6.0, false, 1.0, NULL, veh == player's)`).
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x70C500, conv = cdecl, name = "CShadows::StoreCarLightShadow", expect = "8B 0D 3C F0 B6 00",
       route = "L2", hazards = "x87-transcendental,stack-residue",
       recs = "driving", note = "FSQRT; distance and faded colours written into its own argument slots")]
pub fn store_car_light_shadow(veh: Vehicle, id: u32, tex: u32, pos: GPtr<u8>, fx: u32, fy: u32, sx: u32, sy: u32, r: u32, gg: u32, b: u32, max_angle: u32) {
    let vector = Vector::from(pos);
    let (mut r, mut gg, mut b) = (r, gg, b);
    let cm = CAM_ENTITY.get();
    let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
    let (cx, cy) = (rd::<f32>(cam, 0), rd::<f32>(cam, 4));
    let dy = x(vector.y().read()).fsub_m(cy);
    let dx = x(vector.x().read()).fsub_m(cx);
    let d2 = dx.fmul(dx).fadd(dy.fmul(dy)).to_f32();
    let active = u32::from(CAMERA_ACTIVE_CAM.get());
    let mode = CAM0_MODE.ptr().cast::<u16>().byte_add((active * 0x238) as isize).read();
    let forced = mode == 1 || mode == 0x25 || CUTSCENE_RUNNING.get() != 0;
    let near = !x(d2).fcom(x(k(0x4436_4000))).test_parity(5);
    if !near && !forced {
        return;
    }
    if near && !forced {
        let cm = CAM_ENTITY.get();
        let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
        let dot = x(vector.y().read()).fsub_m(rd::<f32>(cam, 4)).fmul_m(CAM_FORWARD_Y.get())
            .fadd(x(vector.x().read()).fsub_m(rd::<f32>(cam, 0)).fmul_m(CAM_FORWARD_X.get()));
        if jp(x(f32::from_bits(max_angle)).fchs(), dot, 5) {
            return;
        }
    }
    let d = x(d2).fsqrt().to_f32();
    let close = !x(d).fcom(x(k(0x41A2_0000))).test_parity(5);
    if !close && !forced {
        let f = x(d).fsub_m(k(0x4190_0000)).fmul_m(k(0x3DE3_8E39)).fsubr_m(k(K_ONE));
        let sc = |v: u32| (v & !0xFF) | u32::from(X87::from_i32(i32::from(v as u8)).fmul(f).ftol() as u8);
        r = sc(r);
        gg = sc(gg);
        b = sc(b);
    }
    let sp = x(veh.move_speed().x().read());
    let sp = sp.fmul(sp).fadd(x(veh.move_speed().y().read()).fmul(x(veh.move_speed().y().read()))).fadd(x(veh.move_speed().z().read()).fmul(x(veh.move_speed().z().read()))).fsqrt();
    let slow = sp.fmul_m(g::<f32>(0xB7CB5C).read()).fcom(x(k(0x3ECC_CCCD))).test_any(0x41);
    if slow && veh != find_player_vehicle(-1, 0) {
        store_static_shadow_o(veh.ptr().addr() as u32 + id, 2, tex, pos, f32::from_bits(fx).to_bits(), f32::from_bits(fy).to_bits(), f32::from_bits(sx).to_bits(), f32::from_bits(sy).to_bits(), 0x80, r, gg, b, f32::from_bits(0x40C0_0000).to_bits(), f32::from_bits(K_ONE).to_bits(), f32::from_bits(0).to_bits(), 0, f32::from_bits(0x3ECC_CCCD).to_bits());
        return;
    }
    let mine = u32::from(veh == find_player_vehicle(-1, 0));
    store_shadow_to_be_rendered_tex_o(2, GPtr::from_addr(tex as usize), pos, fx, fy, sx, sy, 0x80, r, gg, b, 0x40C0_0000, 0, K_ONE, GPtr::NULL, mine);
}

use crate::bindings::render_buffer_stop_storing;
use sa_world::bindings::rw_im3d_end;
use crate::bindings::set_render_mode_for_shadow_type;
use sa_world::bindings::rw_im3d_render_indexed_primitive;
use sa_world::bindings::rw_im3d_transform;
use crate::bindings::affect_colour_with_lighting;

/// `TempBufferVerticesStored` / `TempBufferIndicesStored` / index list / `TempVertexBuffer`.
const TB_VERTS: usize = 0xC4B950;
const TB_INDEX_LIST: usize = 0xC4B958;
const TB_VERTEX_BUF: usize = 0xC4D958;

/// The inlined `RenderBuffer::RenderStuffInBuffer`: with stored vertices, `RwIm3DTransform(buf, n, NULL,
/// 1)` and on success `RwIm3DRenderIndexedPrimitive(TRILIST, indices, ni)` + `RwIm3DEnd`; both counts 0.
fn flush_temp_buffer() {
    let nv = g::<u32>(TB_VERTS).read();
    if nv != 0 && !rw_im3d_transform(g(TB_VERTEX_BUF), nv, GPtr::NULL, 1).is_null() {
        rw_im3d_render_indexed_primitive(3, g(TB_INDEX_LIST), (TEMP_INDICES_STORED.get()) as i32);
        rw_im3d_end();
    }
    TEMP_INDICES_STORED.set(0);
    g::<u32>(TB_VERTS).write(0);
}

/// `CShadows::RenderStaticShadows()` (0x708300): render states (8,0), (6,1), (12,1), (14,0), (30,0), (9,2)
/// with the temp buffer emptied; every static shadow's "rendered" byte (+0x3B) cleared. For each shadow
/// with polys not yet rendered: `SetRenderModeForShadowType(type)`, its texture's raster, then every later
/// (or same) shadow of that type and texture: per poly bunch, `AffectColourWithLighting(type, +0x3D, rgb,
/// &out)`, the inlined `RenderBuffer::StartStoring(3(n-2), n)` (flushing at 4096 indices / 2048 vertices),
/// the n vertices (bunch position + 0.06 in z, colour `alpha << 24 | out rgb` with alpha =
/// `ftol((1 - [0xC81300] * 0.5) * intensity)`, u/v bytes * 0.005), the indices from 0xC403A8,
/// `RenderBuffer::StopStoring()`; that shadow's +0x3B = 1. A flush closes each group. Finally (12,0),
/// (8,1).
#[hook(addr = 0x708300, conv = cdecl, name = "CShadows::RenderStaticShadows", expect = "A1 24 7B C9 00",
       route = "L2", hazards = "uninit-locals",
       recs = "grove-walk", note = "AffectColourWithLighting may leave the colour locals unwritten")]
pub fn render_static_shadows() {
    TEMP_INDICES_STORED.set(0);
    g::<u32>(TB_VERTS).write(0);
    rs(8, 0);
    rs(6, 1);
    rs(0xC, 1);
    rs(0xE, 0);
    rs(0x1E, 0);
    rs(9, 2);
    for i in 0..48isize {
        wr::<u8>(g::<u8>(STATIC_SHADOWS + 0x3B), i * 0x40, 0);
    }
    let mut out: [u8; 4] = [0; 4];
    for i in 0..48isize {
        let ei = g::<u8>(STATIC_SHADOWS).byte_add(i * 0x40);
        if rd::<u32>(ei, 4) == 0 || rd::<u8>(ei, 0x3B) != 0 {
            continue;
        }
        set_render_mode_for_shadow_type(u32::from(rd::<u8>(ei, 0x36)));
        rs(1, rd::<u32>(rd::<GPtr<u8>>(ei, 0x30), 0));
        for j in i..48isize {
            let ej = g::<u8>(STATIC_SHADOWS).byte_add(j * 0x40);
            let mut pb = rd::<GPtr<u8>>(ej, 4);
            if pb.is_null() || rd::<u8>(ej, 0x36) != rd::<u8>(ei, 0x36) || rd::<u32>(ej, 0x30) != rd::<u32>(ei, 0x30) {
                continue;
            }
            while !pb.is_null() {
                let o = lp(&mut out);
                affect_colour_with_lighting(
                    u32::from(rd::<u8>(ej, 0x36)), u32::from(rd::<u8>(ej, 0x3D)), u32::from(rd::<u8>(ej, 0x37)),
                    u32::from(rd::<u8>(ej, 0x38)), u32::from(rd::<u8>(ej, 0x39)), o.byte_add(1), o.byte_add(2), o.byte_add(3),
                );
                let n = i32::from(rd::<i16>(pb, 0x58));
                let ni = (n * 3 - 6) as u32;
                if TEMP_INDICES_STORED.get().wrapping_add(ni) as i32 >= 0x1000 {
                    flush_temp_buffer();
                }
                if (g::<u32>(TB_VERTS).read().wrapping_add(n as u32) as i32) >= 0x800 {
                    flush_temp_buffer();
                }
                let alpha = x(g::<f32>(0xC81300).read()).fmul_m(k(K_HALF_B)).fsubr_m(k(K_ONE))
                    .fmul(X87::from_i32(i32::from(rd::<i16>(ej, 0x34)))).ftol() as u32;
                let vbase = g::<u8>(TB_VERTEX_BUF).byte_add(g::<u32>(TB_VERTS).read() as isize * 0x24);
                let ibase = g::<u16>(TB_INDEX_LIST).byte_add(TEMP_INDICES_STORED.get() as isize * 2);
                PENDING_INDICES.ptr().cast::<u32>().write(ni);
                PENDING_VERTICES.set(n as u32);
                if rd::<i16>(pb, 0x58) > 0 {
                    let col = (((((alpha << 8) | u32::from(out[1])) << 8) | u32::from(out[2])) << 8) | u32::from(out[3]);
                    let mut kk = 0i32;
                    loop {
                        let v = vbase.byte_add(kk as isize * 0x24);
                        wr::<u32>(v, 0x18, col);
                        let u = X87::from_i32(i32::from(rd::<u8>(pb, 0x5A + kk as isize))).fmul_m(k(0x3BA3_D70A));
                        wr::<f32>(v, 0x1C, u.to_f32());
                        let vv = X87::from_i32(i32::from(rd::<u8>(pb, 0x61 + kk as isize))).fmul_m(k(0x3BA3_D70A));
                        wr::<f32>(v, 0x20, vv.to_f32());
                        let p = pb.byte_add(kk as isize * 12);
                        wr::<u32>(v, 0, rd::<u32>(p, 0));
                        wr::<u32>(v, 4, rd::<u32>(p, 4));
                        wr::<f32>(v, 8, x(rd::<f32>(p, 8)).fadd_m(k(0x3D75_C28F)).to_f32());
                        kk += 1;
                        if kk >= i32::from(rd::<i16>(pb, 0x58)) {
                            break;
                        }
                    }
                }
                let mut m = 0i32;
                while m < (i32::from(rd::<i16>(pb, 0x58)) - 2) * 3 {
                    ibase.wrapping_index(m).write(g::<u16>(0xC403A8).wrapping_index(m).read());
                    m += 1;
                }
                render_buffer_stop_storing();
                pb = rd::<GPtr<u8>>(pb, 0x54);
            }
            wr::<u8>(ej, 0x3B, 1);
        }
        flush_temp_buffer();
    }
    rs(0xC, 0);
    rs(8, 1);
}

use sa_core::bindings::find_player_coors;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_world::bindings::get_vehicle_appearance;
use sa_world::bindings::vector_sub;
use sa_world::bindings::vec_mul_assign as vector_mul_assign;
use crate::birds_render::TEMP_INDICES_STORED;
use crate::bullettraces::CAM0_MODE;
use crate::car_env_map_render::RW_ENGINE_INSTANCE;
use crate::render_buffer_store::PENDING_INDICES;
use crate::render_buffer_store::PENDING_VERTICES;
use crate::shadows_indicator_oil_birds::FIRE_MANAGER;
use crate::shadows_render::SHADOWS_STORED_COUNT;
use crate::shadows_store::TEX_CAR;
use crate::sprite::CAM_FORWARD_X;
use crate::sprite::CAM_FORWARD_Y;
use crate::timecycle::CURRENT_STORED_VALUE;
use sa_anim::cutscene::CUTSCENE_RUNNING;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_world::world::common::CAM_VECTOR;
use sa_world::world::cworld::CURRENT_SCAN_CODE;
use crate::views::{RealTimeShadow, RealTimeShadowManager, ShadowCamera};
use sa_core::views::Entity;
use sa_world::views::Vehicle;
use sa_core::view::View;
use sa_stream::views::BaseModelInfo;
use sa_core::views::EntityFlags;

/// `CShadows::RenderExtraPlayerShadows()` (0x707FA0): with a non-zero time-cycle light shadow
/// strength (i16 0xB7C4EA) and a player vehicle that is not the RC bandit (0x1B9), not a bike
/// (appearance 2) and not of subclass (+0x590) 5, 8 or 9: for each point light (`CPointLights::
/// NumLights` 0xC3F0D0, 0x30 bytes at 0xC3F0E0) of type 0 with extra shadows (+0x2E) and a non-zero
/// colour, closer to the player than its radius (+0x18): intensity = `strength * 5 / 8` (signed
/// division), faded by `1 - (2 dist - r) / r` beyond r/2; the direction light → player is scaled by
/// 1/dist and the vehicle position pushed 1.2 along it (x, y), then by `-(lenY/2 - colModel max.y)` along
/// the forward vector; a type-1 shadow with texture [0xC403E0], front = lenY/2 * forward.xy, side =
/// ±lenX/2 * right.xy (negated when the up vector's z <= 0), rgb 0, z distance 4.5, scale 1.0.
#[hook(addr = 0x707FA0, conv = cdecl, name = "CShadows::RenderExtraPlayerShadows", expect = "83 EC 30 66 83 3D EA C4 B7 00 00",
       route = "L2", hazards = "none", recs = "driving")]
pub fn render_extra_player_shadows() {
    if g::<i16>(0xB7C4EA).read() == 0 {
        return;
    }
    let veh = Vehicle::from(find_player_vehicle(-1, 0));
    if veh.is_null() || veh.model_index().read() == 0x1B9 || get_vehicle_appearance(veh.into()) as i32 == 2 {
        return;
    }
    let sub = veh.kind().raw().read() as u32;
    if sub == 9 || sub == 8 || sub == 5 {
        return;
    }
    if NUM_LIGHTS.get() <= 0 {
        return;
    }
    let mut i = 0i32;
    while i < NUM_LIGHTS.get() {
        let l = g::<u8>(0xC3F0E0).byte_add(i as isize * 0x30);
        i += 1;
        if rd::<u8>(l, 0x2C) != 0 || rd::<u8>(l, 0x2E) == 0 {
            continue;
        }
        let nz = |o: isize| jp(x(rd::<f32>(l, o)), X87::zero(), 0x44);
        if !(nz(0x1C) || nz(0x20) || nz(0x24)) {
            continue;
        }
        let mut tmp = [0u32; 3];
        let mut dir = [0f32; 3];
        let pc = GPtr::<f32>::cast::<u8>(find_player_coors(GPtr::<u8>::cast::<f32>(lp(&mut tmp)), -1));
        vector_sub(lp(&mut dir), l, pc);
        let mag = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(lp(&mut dir))));
        let radius = rd::<f32>(l, 0x18);
        if jp(mag, x(radius), 5) {
            continue;
        }
        let s5 = i32::from(g::<i16>(0xB7C4EA).read()) * 5;
        let s58 = (s5 + ((s5 >> 31) & 7)) >> 3;
        let inten = if !jp(mag, x(radius).fmul_m(k(K_HALF_B)), 5) {
            s58
        } else {
            mag.fadd(mag).fsub_m(radius).fdiv_m(radius).fsubr_m(k(K_ONE)).fmul(X87::from_i32(s58)).ftol() as u32 as i32
        };
        vector_mul_assign(lp(&mut dir), f32::from_bits(x(k(K_ONE)).fdiv(mag).to_f32().to_bits()));
        let pv = find_player_vehicle(-1, 0);
        let m = rd::<GPtr<u8>>(pv, 0x14);
        let src = if m.is_null() { pv.byte_add(4) } else { m.byte_add(0x30) };
        let mut v: [f32; 3] = src.cast::<[f32; 3]>().read();
        v[0] = x(dir[0]).fmul_m(k(0x3F99_999A)).fsubr_m(v[0]).to_f32();
        v[1] = x(dir[1]).fmul_m(k(0x3F99_999A)).fsubr_m(v[1]).to_f32();
        let c1 = get_col_model(veh.into());
        let c2 = get_col_model(veh.into());
        let len_y = x(ColModel::from(c1).bound_box().max().y().read()).fsub_m(ColModel::from(c2).bound_box().min().y().read()).to_f32();
        let c3 = get_col_model(veh.into());
        let c4 = get_col_model(veh.into());
        let len_x = x(ColModel::from(c3).bound_box().max().x().read()).fsub_m(ColModel::from(c4).bound_box().min().x().read()).to_f32();
        let c5 = get_col_model(veh.into());
        let mat = veh.matrix().get();
        let hy = x(len_y).fmul_m(k(K_HALF_B));
        let t = hy.fsub_m(ColModel::from(c5).bound_box().max().y().read());
        v[0] = t.fmul_m(mat.forward().x().read()).fsubr_m(v[0]).to_f32();
        v[1] = t.fmul_m(mat.forward().y().read()).fsubr_m(v[1]).to_f32();
        let upright = !x(mat.up().z().read()).fcom(X87::zero()).test_any(0x41);
        let hx = x(len_x).fmul_m(k(K_HALF_B));
        let (mut sy, mut sx) = (hx.fmul_m(mat.right().y().read()), hx.fmul_m(mat.right().x().read()));
        if !upright {
            sy = sy.fchs();
            sx = sx.fchs();
        }
        let fy = hy.fmul_m(mat.forward().y().read()).to_f32().to_bits();
        let fx = hy.fmul_m(mat.forward().x().read()).to_f32().to_bits();
        let tex = TEX_CAR.ptr().cast::<GPtr<u8>>().read();
        store_shadow_to_be_rendered_tex_o(1, tex, lp(&mut v), fx, fy, sx.to_f32().to_bits(), sy.to_f32().to_bits(), inten as u32, 0, 0, 0, 0x4090_0000, 0, K_ONE, GPtr::NULL, 0);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_SHADOW_CAMERA_UPDATE_ATOMIC,
    HOOK_RENDER_EXTRA_PLAYER_SHADOWS,
    HOOK_RENDER_STATIC_SHADOWS,
    HOOK_GENERATE_POLYS_FOR_STATIC_SHADOW_PORT,
    HOOK_STORE_CAR_LIGHT_SHADOW,
    HOOK_STORE_STATIC_SHADOW,
    HOOK_UPDATE_PERMANENT_SHADOWS,
    HOOK_CAST_PLAYER_SHADOW_SECTOR_LIST,
    HOOK_CAST_SHADOW_SECTOR_LIST,
    HOOK_CAST_REAL_TIME_SHADOW_SECTOR_LIST,
    HOOK_SHADOW_CAMERA_SET_CENTER,
    HOOK_SHADOW_CAMERA_INVERT_RASTER,
    HOOK_SHADOW_CAMERA_DRAW_OUTLINE_BORDER,
    HOOK_REAL_TIME_SHADOW_SET_LIGHT_PROPERTIES,
    HOOK_REAL_TIME_SHADOW_GET_SHADOW_RW_TEXTURE,
    HOOK_REAL_TIME_SHADOW_DRAW_BORDER_AROUND_TEXTURE,
    HOOK_IM2D_RENDER_QUAD,
    HOOK_SHADOW_CAMERA_UPDATE_CLUMP,
    HOOK_SHADOW_CAMERA_RASTER_RESAMPLE,
    HOOK_SHADOW_CAMERA_RASTER_BLUR,
    HOOK_SHADOW_CAMERA_DRAW_BLURRY_RASTER2,
    HOOK_REAL_TIME_SHADOW_UPDATE,
    HOOK_REAL_TIME_SHADOW_MANAGER_UPDATE,
    HOOK_RTS_MANAGER_REINIT_PORT,
    HOOK_STORE_SHADOW_TO_BE_RENDERED_TEX,
    HOOK_STORE_REAL_TIME_SHADOW,
];
