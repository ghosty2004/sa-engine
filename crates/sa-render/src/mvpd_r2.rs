//! WRITER-MVP-D (batch `mvpd-render-2`): `CBirds` (spawn and per-frame update) on the in-world path.
//!
//! Ported from the 1.0 US bytes; gta-reversed `Birds.cpp` as reading aid. x87 arithmetic follows the
//! original's instruction order on the `sa_math::x87::X87` model; every direct `call rand` runs under
//! `orig::at_site` with the original return address. Bird layout (0x44 bytes, 6 at 0xC6A8B0,
//! `CBirds::NumberOfBirds` 0xC6A8A4): position +0, velocity +0xC, target velocity +0x18, angle +0x24,
//! next update time +0x28, wing period +0x2C, wing speed +0x30, max distance +0x34, mode +0x38,
//! colours +0x39..+0x3E, active +0x3F, curving +0x40.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{g, jp, k, rd, wr, x};

use sa_core::bindings::general_random_int_in_range as random_int_in_range;
use sa_core::bindings::vector_normalise;
use crate::bindings::get_water_level_no_waves as water_level_no_waves;
use sa_core::bindings::world_get_is_line_of_sight_clear as is_line_of_sight_clear;
use crate::bindings::create_number_of_birds as create_number_of_birds_o;
use sa_core::bindings::random_float_in_range;
use sa_core::shared_globals::CAM_ENTITY;
use crate::globals::STREAM_AFTER_RAIN_TIMER;
use sa_core::timer::FRAME_COUNTER;
use sa_world::globals::WIND;
use sa_core::shared_globals::RAIN;

const BIRDS: usize = 0xC6A8B0;

use sa_core::field::ptr_of as lp;

use sa_core::crt::rand_at;

/// `CBirds::CreateNumberOfBirds(CVector start, CVector target, int32 count, eBirdsBiome type, bool
/// checkObstacles)` (0x711EF0, cdecl). Max distance by type (0: 45, 1: 80, else 40). For each of
/// `count` birds with a free slot: position = start; `d = normalise(target - pos)`; the target becomes
/// `pos + d * maxDist * 2.4` (written into the target argument slots); with `checkObstacles` a blocked
/// `GetIsLineOfSightClear(pos, target, buildings)` skips the bird (its position stays written). Then
/// `r = rand() % 31`, angle `atan2(d.x, d.y)`, period `1000 - 12 r`, the slot active (mode 1, no
/// curving, next update 0), the position offset by the per-index tables 0x8D5250/68/80, speed
/// `r * 0.02 + 4 | 3 | 5` (type 0 | 1 | 2) along `d` into both velocities and type-specific colours and
/// wing speed from further `rand()` calls; `NumberOfBirds + 1` (also for unknown types).
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x711EF0, conv = cdecl, name = "CBirds::CreateNumberOfBirds", expect = "8B 44 24 20 83 EC 5C",
       route = "L2", hazards = "x87-transcendental,stack-residue",
       recs = "grove-walk", note = "FPATAN angle; writes the scaled target into its own argument slots; rand sites")]
pub fn create_number_of_birds(sx: u32, sy: u32, sz: u32, tx: u32, ty: u32, tz: u32, count: i32, kind: i32, check: u32) {
    let max_dist = match kind {
        0 => 0x4234_0000u32,
        1 => 0x42A0_0000,
        _ => 0x4220_0000,
    };
    let md = f32::from_bits(max_dist);
    let mut target: [u32; 3] = [tx, ty, tz];
    let mut i = 0i32;
    while i < count {
        let slot = (0..6isize).find(|&s| rd::<u8>(g::<u8>(BIRDS), s * 0x44 + 0x3F) == 0);
        let Some(slot) = slot else {
            i += 1;
            continue;
        };
        let b = g::<u8>(BIRDS).byte_add(slot * 0x44);
        wr::<u32>(b, 0, sx);
        wr::<u32>(b, 4, sy);
        wr::<u32>(b, 8, sz);
        let mut d: [f32; 3] = [
            x(f32::from_bits(target[0])).fsub_m(rd::<f32>(b, 0)).to_f32(),
            x(f32::from_bits(target[1])).fsub_m(rd::<f32>(b, 4)).to_f32(),
            x(f32::from_bits(target[2])).fsub_m(rd::<f32>(b, 8)).to_f32(),
        ];
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut d)));
        let k24 = k(0x4019_999A);
        let zk = x(x(d[2]).fmul_m(md).to_f32()).fmul_m(k24);
        let xk = x(x(d[0]).fmul_m(md).fmul_m(k24).to_f32());
        let yk = x(d[1]).fmul_m(md).fmul_m(k24);
        target[0] = xk.fadd_m(rd::<f32>(b, 0)).to_f32().to_bits();
        target[1] = yk.fadd_m(rd::<f32>(b, 4)).to_f32().to_bits();
        target[2] = zk.fadd_m(rd::<f32>(b, 8)).to_f32().to_bits();
        if check as u8 != 0 && is_line_of_sight_clear(b, lp(&mut target), 1, 0, 0, 0, 0, 0, 0) == 0 {
            i += 1;
            continue;
        }
        let r = rand_at(0x71_204A);
        let angle = x(d[0]).fpatan(x(d[1]));
        let r31 = r % 31;
        wr::<u32>(b, 0x34, max_dist);
        wr::<u8>(b, 0x3F, 1);
        wr::<u8>(b, 0x38, 1);
        wr::<u32>(b, 0x28, 0);
        wr::<u8>(b, 0x40, 0);
        let period = 1000 - r31 * 12;
        wr::<i32>(b, 0x2C, period);
        wr::<f32>(b, 0x24, angle.to_f32());
        let off = |t: usize| g::<f32>(t).byte_add(i as isize * 4).read();
        wr::<f32>(b, 0, x(off(0x8D5250)).fadd_m(rd::<f32>(b, 0)).to_f32());
        wr::<f32>(b, 4, x(off(0x8D5268)).fadd_m(rd::<f32>(b, 4)).to_f32());
        wr::<f32>(b, 8, x(off(0x8D5280)).fadd_m(rd::<f32>(b, 8)).to_f32());
        let set_vel = |base: u32| {
            let s = X87::from_i32(r31).fmul_m(k(0x3CA3_D70A)).fadd_m(k(base));
            let v = [x(d[0]).fmul(s).to_f32(), x(d[1]).fmul(s).to_f32(), x(d[2]).fmul(s).to_f32()];
            for (c, val) in v.iter().enumerate() {
                wr::<f32>(b, 0x18 + c as isize * 4, *val);
                wr::<f32>(b, 0xC + c as isize * 4, *val);
            }
        };
        let k7c = k(0x3800_0100);
        match kind {
            0 => {
                set_vel(0x4080_0000);
                let c1 = ((rand_at(0x71_229E) as u8) & 0x3F).wrapping_add(0x50);
                for o in [0x3B, 0x3A, 0x39] {
                    wr::<u8>(b, o, c1);
                }
                let c2 = ((rand_at(0x71_22B0) as u8) & 0x3F).wrapping_sub(0x4C);
                for o in [0x3E, 0x3D, 0x3C] {
                    wr::<u8>(b, o, c2);
                }
                let rr = rand_at(0x71_22C2);
                wr::<i32>(b, 0x2C, period);
                let w = X87::from_i32(rr).fmul_m(k7c).fmul_m(k(0x3ECC_CCCE)).fadd_m(k(0x3F4C_CCCD));
                wr::<f32>(b, 0x30, w.to_f32());
            }
            1 => {
                wr::<u8>(b, 0x39, 0x1E);
                wr::<u8>(b, 0x3A, 0xF);
                wr::<u8>(b, 0x3B, 0xA);
                wr::<u8>(b, 0x3C, 0x50);
                wr::<u8>(b, 0x3D, 0xF);
                wr::<u8>(b, 0x3E, 0xA);
                set_vel(0x4040_0000);
                let rr = rand_at(0x71_21F2);
                wr::<i32>(b, 0x2C, (0x7D - r31) * 12);
                let w = X87::from_i32(rr).fmul_m(k7c).fmul_m(k(0x3F00_0000)).fadd_m(k(0x4000_0000));
                wr::<f32>(b, 0x30, w.to_f32());
                if rand_at(0x71_2224) & 4 != 0 {
                    wr::<i32>(b, 0x2C, 1_000_000);
                }
                if rand_at(0x71_2234) & 8 != 0 {
                    wr::<u8>(b, 0x40, 1);
                }
            }
            2 => {
                set_vel(0x40A0_0000);
                let c1 = ((rand_at(0x71_212D) as u8) & 0x7F).wrapping_add(0x80);
                for o in [0x3B, 0x3A, 0x39] {
                    wr::<u8>(b, o, c1);
                }
                let c2 = ((rand_at(0x71_213F) as u8) & 0x7F).wrapping_add(0x80);
                for o in [0x3E, 0x3D, 0x3C] {
                    wr::<u8>(b, o, c2);
                }
                let rr = rand_at(0x71_2151);
                wr::<i32>(b, 0x2C, 500 - r31 * 6);
                let w = X87::from_i32(rr).fmul_m(k7c).fmul_m(k(0x3DCC_CCD0)).fadd_m(k(0x3F00_0000));
                wr::<f32>(b, 0x30, w.to_f32());
            }
            _ => {}
        }
        NUM_BIRDS.set(NUM_BIRDS.get() + 1);
        i += 1;
    }
}

/// `CBirds::Update()` (0x712330). Spawning (outside interiors, fewer than 6 birds, hours 6..21, on
/// frame `& 0x1FF == 6`): `n = GetRandomNumberInRange(1, 7 - NumberOfBirds)`; type 0 (camera matrix
/// +0xE4 below 30), else type 1 (weather 0xC81314 == 4, n capped at `3 - NumberOfBirds`) or 2; two
/// discarded `rand()`s; height = camera z + `GetRandomNumberInRange` (4..13 | 15..25 | 2..10) which
/// must exceed 5; distance 45 | 80 | 40; angle `(rand() & 0xFF) * 0.0245` on odd `rand()`, else the
/// camera front's heading `atan2(f.x, f.y)` plus `((rand() & 0xFF) - 128) / 256`; the start
/// `camera + (sin, cos) * distance` must be at least 4 above water (`GetWaterLevelNoWaves`); the birds
/// fly towards `camera + front.xy * 8` at that height (`CreateNumberOfBirds(…, n, type, true)`).
/// Then the bird `FrameCounter % 6` is removed beyond its max distance (2D). Every active bird in mode
/// 1 past its update time: curving birds rotate their target velocity by `timeStep * 0.002`; the
/// velocity eases to the target by `min(timeStep * 0.02 * 0.5, 1)`, the position moves by
/// `velocity * timeStep * 0.02` and the angle becomes `atan2(target.x, target.y)`.
#[hook(addr = 0x712330, conv = cdecl, name = "CBirds::Update", expect = "A1 3C F0 B6 00",
       route = "L2", hazards = "x87-transcendental",
       recs = "grove-walk", note = "FSIN/FCOS/FPATAN; rand sites 0x7123FE, 0x712403, 0x71247E, 0x712487, 0x7124FB")]
pub fn birds_update() {
    let cm = CAM_ENTITY.get();
    let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
    let c: [f32; 3] = cam.cast::<[f32; 3]>().read();
    'spawn: {
        if g::<i32>(0xB72914).read() != 0 {
            break 'spawn;
        }
        let nb = NUM_BIRDS.get();
        if nb >= 6 {
            break 'spawn;
        }
        let hour = CLOCK_HOURS.get();
        if hour >= 0x16 || hour <= 5 {
            break 'spawn;
        }
        if FRAME_COUNTER.get() & 0x1FF != 6 {
            break 'spawn;
        }
        let mut n = random_int_in_range(1, 7 - nb);
        let kind = if !jp(x(CAM_DIST_TO_WATER.get()), x(k(0x41F0_0000)), 5) {
            0
        } else if WEATHER_REGION.ptr().cast::<u16>().read() == 4 {
            let m = 3 - NUM_BIRDS.get();
            if n >= m {
                n = m;
            }
            1
        } else {
            2
        };
        if n <= 0 {
            break 'spawn;
        }
        rand_at(0x71_23FE);
        rand_at(0x71_2403);
        let (lo, hi, dist) = match kind {
            0 => (0x4080_0000, 0x4150_0000, 0x4234_0000u32),
            1 => (0x4170_0000, 0x41C8_0000, 0x42A0_0000),
            _ => (0x4000_0000, 0x4120_0000, 0x4220_0000),
        };
        let h = X87::from_f64_exact(random_float_in_range(f32::from_bits(lo), f32::from_bits(hi)).to_f64()).fadd_m(c[2]);
        let height = h.to_f32();
        if h.fcom(x(k(0x40A0_0000))).test_any(0x41) {
            break 'spawn;
        }
        let angle = if rand_at(0x71_247E) & 1 != 0 {
            X87::from_i32(rand_at(0x71_2487) & 0xFF).fmul_m(k(0x3CC8_F5C3))
        } else {
            let mut v: [u32; 3] = [g::<u32>(0xB6F9AC).read(), g::<u32>(0xB6F9B0).read(), 0];
            if !jp(x(f32::from_bits(v[0])), X87::zero(), 0x44) {
                v[0] = 0x3C23_D70A;
            }
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut v)));
            let a = X87::from_i32((rand_at(0x71_24FB) & 0xFF) - 0x80).fmul_m(k(0x3B80_0000));
            a.fadd(x(f32::from_bits(v[0])).fpatan(x(f32::from_bits(v[1]))))
        };
        let df = f32::from_bits(dist);
        let px = angle.fsin().fmul_m(df).fadd_m(c[0]).to_f32().to_bits();
        let py = angle.fcos().fmul_m(df).fadd_m(c[1]).to_f32().to_bits();
        let mut wl = 0f32;
        if water_level_no_waves(f32::from_bits(px).to_bits(), f32::from_bits(py).to_bits(), f32::from_bits(height.to_bits()).to_bits(), GPtr::<u8>::cast::<f32>(lp(&mut wl)), GPtr::NULL, GPtr::NULL) != 0 && jp(x(wl).fadd_m(k(0x4080_0000)), x(height), 5) {
            break 'spawn;
        }
        let mut f: [u32; 3] = [g::<u32>(0xB6F9AC).read(), g::<u32>(0xB6F9B0).read(), 0];
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut f)));
        let tx = x(f32::from_bits(f[0])).fmul_m(k(0x4100_0000)).fadd_m(c[0]).to_f32().to_bits();
        let ty = x(f32::from_bits(f[1])).fmul_m(k(0x4100_0000)).fadd_m(c[1]).to_f32().to_bits();
        create_number_of_birds_o(px, py, height.to_bits(), tx, ty, height.to_bits(), (n as u32) as i32, (kind as u32) as i32, 1);
    }
    let i = (FRAME_COUNTER.get() % 6) as isize;
    let b = g::<u8>(BIRDS).byte_add(i * 0x44);
    if rd::<u8>(b, 0x3F) == 1 {
        let dy = x(rd::<f32>(b, 4)).fsub_m(c[1]);
        let dx = x(rd::<f32>(b, 0)).fsub_m(c[0]);
        let m = x(rd::<f32>(b, 0x34));
        let d2 = dx.fmul(dx).fadd(dy.fmul(dy));
        if !jp(m.fmul(m), d2, 5) {
            NUM_BIRDS.set(NUM_BIRDS.get() - 1);
            wr::<u8>(b, 0x3F, 0);
        }
    }
    let now = g::<u32>(0xB7CB84).read();
    for j in 0..6isize {
        let b = g::<u8>(BIRDS).byte_add(j * 0x44);
        if rd::<u8>(b, 0x3F) != 1 || rd::<u8>(b, 0x38) != 1 || now <= rd::<u32>(b, 0x28) {
            continue;
        }
        if rd::<u8>(b, 0x40) != 0 {
            let a = x(g::<f32>(0xB7CB5C).read()).fmul_m(k(0x3B03_126F));
            let (s, co) = (a.fsin(), a.fcos());
            let vx = x(rd::<f32>(b, 0x18));
            let vy = x(rd::<f32>(b, 0x1C));
            wr::<f32>(b, 0x18, co.fmul(vx).fadd(s.fmul(vy)).to_f32());
            wr::<f32>(b, 0x1C, co.fmul(vy).fsub(s.fmul(vx)).to_f32());
        }
        let t = x(g::<f32>(0xB7CB5C).read()).fmul_m(k(0x3CA3_D70A));
        let mut f = x(k(0x3F00_0000)).fmul(t);
        let v: [f32; 3] = [rd::<f32>(b, 0x18), rd::<f32>(b, 0x1C), rd::<f32>(b, 0x20)];
        if !jp(X87::one(), f, 5) {
            f = X87::one();
        }
        let fvx = x(v[0]).fmul(f);
        let fvy = x(v[1]).fmul(f).to_f32();
        let fvz = x(v[2]).fmul(f).to_f32();
        let omf = X87::one().fsub(f);
        let a0 = omf.fmul_m(rd::<f32>(b, 0xC)).to_f32();
        let a1 = omf.fmul_m(rd::<f32>(b, 0x10)).to_f32();
        let a2 = omf.fmul_m(rd::<f32>(b, 0x14)).to_f32();
        wr::<f32>(b, 0xC, x(a0).fadd(fvx).to_f32());
        wr::<f32>(b, 0x10, x(a1).fadd_m(fvy).to_f32());
        wr::<f32>(b, 0x14, x(a2).fadd_m(fvz).to_f32());
        let mx = t.fmul_m(rd::<f32>(b, 0xC));
        let my = t.fmul_m(rd::<f32>(b, 0x10)).to_f32();
        let mz = t.fmul_m(rd::<f32>(b, 0x14)).to_f32();
        wr::<f32>(b, 0, mx.fadd_m(rd::<f32>(b, 0)).to_f32());
        wr::<f32>(b, 4, x(my).fadd_m(rd::<f32>(b, 4)).to_f32());
        wr::<f32>(b, 8, x(mz).fadd_m(rd::<f32>(b, 8)).to_f32());
        wr::<f32>(b, 0x24, x(v[0]).fpatan(x(v[1])).to_f32());
    }
}

use sa_world::bindings::camera_is_sphere_visible_m;
use crate::bindings::stencil_graphics_high_quality;
use sa_core::bindings::defined_state;
use sa_core::bindings::find_player_vehicle;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::render_weapon_peds_for_pc;
use sa_core::bindings::rs_camera_begin_update;
use sa_core::bindings::rw_camera_end_update;
use sa_rwcore::bindings::rw_raster_destroy;
use sa_core::bindings::link_list_clear as fun_53e8d0;
use sa_core::bindings::render_scene;
use sa_core::bindings::rw_camera_clear;
orig! {
    /// `CCullZones::FindMirrorAttributesForCoors(CVector)` (0x72DA70; by value)
    fn find_mirror_attributes(px: u32, py: u32, pz: u32) -> GPtr<u8> = cdecl 0x72DA70 => unported;
    /// `CMirrors::CreateBuffer()` (0x7230A0)
    fn mirrors_create_buffer() = cdecl 0x7230A0 => unported;
    /// `CMirrors::BuildCameraMatrixForScreens(CMatrix&)` (0x7266B0)
    fn mirrors_build_camera_matrix_for_screens(m: GPtr<u8>) = cdecl 0x7266B0 => crate::mirrors::build_camera_matrix_for_screens;
    /// `CCamera::DealWithMirrorBeforeConstructRenderList(bool, CVector normal, float v, CMatrix*)` (0x50B510)
    #[allow(clippy::too_many_arguments)]
    fn camera_deal_with_mirror(this: GPtr<u8>, active: u32, nx: u32, ny: u32, nz: u32, v: u32, m: GPtr<u8>) = thiscall 0x50B510 => unported;
    /// `CCamera::SetCameraUpForMirror()` (0x51A560)
    fn camera_set_up_for_mirror(this: GPtr<u8>) = thiscall 0x51A560 => unported;
    /// `CCamera::RestoreCameraAfterMirror()` (0x51A5A0)
    fn camera_restore_after_mirror(this: GPtr<u8>) = thiscall 0x51A5A0 => unported;
}

const M_NORMAL: usize = 0xC803D8;
const THE_CAMERA: usize = 0xB6F028;
/// `Scene.m_pRwCamera`
const SCENE_CAMERA: usize = 0xC1703C;

fn destroy_mirror_buffers() {
    let b = BUFFER.ptr().cast::<GPtr<u8>>().read();
    if !b.is_null() {
        rw_raster_destroy(b);
        BUFFER.set(0);
    }
    let z = Z_BUFFER.ptr().cast::<GPtr<u8>>().read();
    if !z.is_null() {
        rw_raster_destroy(z);
        Z_BUFFER.set(0);
    }
}

/// `CMirrors::BeforeConstructRenderList()` (0x726DF0). A pending reset (`[0xC7C729]`) is cleared and drops
/// the buffers, type and flags. No mirror when the player's vehicle is of type 3 or 4 (+0x594) or the
/// camera is in no mirror cull zone (`FindMirrorAttributesForCoors`); screen mirrors (flag 2 at +0x17)
/// need one of the two screens (corner averages of 0x8D5DD8 / 0x8D5E08, radius 8) visible
/// (`IsSphereVisible` with the matrix 0xB6FA74, or 0xB6FABC when `TheCamera` +0x970 got set). Active:
/// `MirrorV` = +0x10, normal = (i8 +0x14..+0x16) * 0.01, flags = +0x17, type 2 (1 when |normal.z| <=
/// 0.7), `CreateBuffer()`. Inactive: type 0, buffers destroyed, flags 0. Then
/// `TheCamera.DealWithMirrorBeforeConstructRenderList(active, normal, V, NULL)`, or with a local matrix
/// from `BuildCameraMatrixForScreens` (destroyed afterwards) for screens or when `[0xC7C72A]` is set.
#[hook(addr = 0x726DF0, conv = cdecl, name = "CMirrors::BeforeConstructRenderList", expect = "6A FF 68 18 8D 84 00",
       route = "split", hazards = "uninit-locals",
       recs = "grove-walk",
       note = "raster create/destroy (RW heap); the active flag is passed as a dword whose upper bytes the original leaves unwritten; SEH frame for the local CMatrix")]
pub fn mirrors_before_construct_render_list() {
    let mut active = 0u32;
    if MIRRORS_D3D_RESTORED.ptr().cast::<u8>().read() != 0 {
        MIRRORS_D3D_RESTORED.ptr().cast::<u8>().write(0);
        destroy_mirror_buffers();
        M_TYPE.set(0);
        M_FLAGS.set(0);
    }
    'found: {
        let veh = Vehicle::from(find_player_vehicle(-1, 0));
        if !veh.is_null() {
            let t = veh.sub_kind().raw().read() as u32;
            if t == 3 || t == 4 {
                break 'found;
            }
        }
        let cm = CAM_ENTITY.get();
        let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
        let attrs = find_mirror_attributes(rd::<u32>(cam, 0), rd::<u32>(cam, 4), rd::<u32>(cam, 8));
        if attrs.is_null() {
            break 'found;
        }
        active = 1;
        if rd::<u8>(attrs, 0x17) & 2 != 0 {
            active = 0;
            for s in 0..2isize {
                let e = g::<u8>(0x8D5DF8).byte_add(s * 0x30);
                let q = k(0x3E80_0000);
                let f = |o: isize| rd::<f32>(e, o);
                let z = x(f(-0x18)).fadd_m(f(-0xC)).fadd_m(f(0xC)).fadd_m(f(0)).fmul_m(q);
                CAMERA_MIRROR_ACTIVE.set(0);
                let y = x(f(-0x1C)).fadd_m(f(-0x10)).fadd_m(f(8)).fadd_m(f(-4)).fmul_m(q);
                let xx = x(f(-0x20)).fadd_m(f(-0x14)).fadd_m(f(-8)).fadd_m(f(4)).fmul_m(q);
                let mut c: [f32; 3] = [xx.to_f32(), y.to_f32(), z.to_f32()];
                if camera_is_sphere_visible_m(g(THE_CAMERA), lp(&mut c), f32::from_bits(0x4100_0000), CAMERA_VIEW_MATRIX.ptr().cast()) != 0
                    || (CAMERA_MIRROR_ACTIVE.get() != 0 && camera_is_sphere_visible_m(g(THE_CAMERA), lp(&mut c), f32::from_bits(0x4100_0000), CAMERA_MIRROR_VIEW_MATRIX.ptr().cast()) != 0)
                {
                    active = 1;
                }
            }
            if active == 0 {
                break 'found;
            }
        }
        M_V.set(rd::<u32>(attrs, 0x10));
        let s = |o: isize| X87::from_i32(i32::from(rd::<i8>(attrs, o))).fmul_m(k(0x3C23_D70A));
        let nz = s(0x16);
        let ny = s(0x15);
        let nx = s(0x14);
        g::<f32>(M_NORMAL).write(nx.to_f32());
        g::<f32>(M_NORMAL + 4).write(ny.to_f32());
        g::<f32>(M_NORMAL + 8).write(nz.to_f32());
        M_FLAGS.ptr().cast::<i32>().write(i32::from(rd::<i8>(attrs, 0x17)));
        let az = if jp(nz, X87::zero(), 5) { nz } else { nz.fchs() };
        M_TYPE.set(2);
        if az.fcom(x(k(0x3F33_3333))).test_any(0x41) {
            M_TYPE.set(1);
        }
        mirrors_create_buffer();
        return deal(active);
    }
    M_TYPE.set(0);
    destroy_mirror_buffers();
    M_TYPE.set(0);
    M_FLAGS.set(0);
    deal(active)
}

/// The tail of `BeforeConstructRenderList` (0x727066).
fn deal(active: u32) {
    let n = |o: usize| g::<u32>(M_NORMAL + o).read();
    if M_FLAGS.ptr().cast::<u8>().read() & 2 == 0 && MIRROR_FLAG2.get() == 0 {
        camera_deal_with_mirror(g(THE_CAMERA), active, n(0), n(4), n(8), M_V.get(), GPtr::NULL);
        return;
    }
    let mut m = [0u32; 0x12];
    mirrors_build_camera_matrix_for_screens(lp(&mut m));
    camera_deal_with_mirror(g(THE_CAMERA), active, n(0), n(4), n(8), M_V.get(), lp(&mut m));
    matrix_dtor(lp(&mut m));
}

/// `CMirrors::BeforeMainRender()` (0x727140): with a mirror type, the scene camera renders into the
/// mirror buffers (frame +0x60 / z +0x64 swapped in), `TheCamera.SetCameraUpForMirror()`, clear to
/// (0,0,0,255) with mode 7 (high-quality stencil) or 3; inside `RsCameraBeginUpdate`:
/// `bRenderingReflection` (0xC7C728) set, `DefinedState()`, `RenderScene()`,
/// `RenderWeaponPedsForPC()`, 0x53E8D0 on 0xC88224, flag cleared, `RwCameraEndUpdate`, the camera's
/// buffers restored and `TheCamera.RestoreCameraAfterMirror()` — the restore is skipped when the
/// begin fails (original behaviour).
#[hook(addr = 0x727140, conv = cdecl, name = "CMirrors::BeforeMainRender", expect = "51 A1 24 C7 C7 00",
       unverified = "mvpd-render-2-r", route = "L3-only", hazards = "none",
       recs = "grove-walk", note = "renders the whole scene into the mirror buffer (nested RenderScene)")]
pub fn mirrors_before_main_render() {
    if M_TYPE.get() == 0 {
        return;
    }
    let cam = g::<GPtr<u8>>(SCENE_CAMERA).read();
    let fb = rd::<u32>(cam, 0x60);
    let zb = rd::<u32>(cam, 0x64);
    wr::<u32>(cam, 0x60, BUFFER.get());
    wr::<u32>(g::<GPtr<u8>>(SCENE_CAMERA).read(), 0x64, Z_BUFFER.get());
    camera_set_up_for_mirror(g(THE_CAMERA));
    let mut col: [u8; 4] = [0, 0, 0, 0xFF];
    let mode = if stencil_graphics_high_quality() != 0 { 7 } else { 3 };
    rw_camera_clear(g::<GPtr<u8>>(SCENE_CAMERA).read(), lp(&mut col), mode);
    if rs_camera_begin_update(g::<GPtr<u8>>(SCENE_CAMERA).read()) == 0 {
        return;
    }
    RENDERING_REFLECTION.set(1);
    defined_state();
    render_scene();
    render_weapon_peds_for_pc();
    fun_53e8d0(g(0xC88224));
    RENDERING_REFLECTION.set(0);
    rw_camera_end_update(g::<GPtr<u8>>(SCENE_CAMERA).read());
    wr::<u32>(g::<GPtr<u8>>(SCENE_CAMERA).read(), 0x60, fb);
    wr::<u32>(g::<GPtr<u8>>(SCENE_CAMERA).read(), 0x64, zb);
    camera_restore_after_mirror(g(THE_CAMERA));
}

use sa_core::bindings::find_player_ped;
use crate::bindings::cam_no_rain;
use crate::bindings::player_no_rain;
use crate::bindings::fx_add_particle;
use sa_world::bindings::fx_prt_mult_ctor;
use sa_world::bindings::world_process_vertical_line as process_vertical_line;
use crate::birds_render::NUM_BIRDS;
use crate::clouds::CAM_ORIENTATION;
use crate::clouds_render::UNDER_WATERNESS;
use crate::clouds_render::WIND_DIR_Y;
use crate::mirrors::BUFFER;
use crate::mirrors::Z_BUFFER;
use crate::mirrors_render::MIRROR_FLAG2;
use crate::mirrors_render::M_FLAGS;
use crate::mirrors_render::M_TYPE;
use crate::waterlevel::CAM_DIST_TO_WATER;
use sa_core::game::MIRRORS_D3D_RESTORED;
use sa_core::light::CLOCK_HOURS;
use sa_world::world::common::CAMERA_MIRROR_ACTIVE;
use sa_world::world::common::CAMERA_MIRROR_VIEW_MATRIX;
use sa_world::world::common::CAMERA_VIEW_MATRIX;
use sa_world::world::common::CAM_VECTOR;
use sa_world::world::common::WEATHER_REGION;
use sa_world::views::Vehicle;
use sa_core::view::View;
pub use sa_core::shared_globals::RENDERING_REFLECTION;

sa_core::globals! {
    list GLOBALS;
    pub static M_V @ 0xC7C61C: u32 = 0;
    pub static RAINED_RECENTLY @ 0xC81328: u32 = 0;
    pub static RAIN_HAZE_ALPHA @ 0xC81410: f32 = 0.0;
    /// `RAIN_HAZE_ALPHA_MULT`
    pub(crate) static RAIN_HAZE_ALPHA_MULT @ 0x8D5FF0: f32 = 1.0;
}

orig! {
    /// `CCamera::GetLookingLRBFirstPerson()` (0x50AE60, bool in AL)
    fn camera_looking_lrb_first_person(this: GPtr<u8>) -> u8 = thiscall 0x50AE60 => unported;
    /// `CVehicle::CarHasRoof()` (0x6D25D0, bool in AL)
    fn car_has_roof(v: GPtr<u8>) -> u8 = thiscall 0x6D25D0 => unported;
}

/// `CWeather::AddRain()` (0x72A9A0). Nothing under a no-rain cull zone (camera or player), with
/// `[0xC8132C] > 0`, inside an interior (current area or the player ped's area), with the camera above
/// 900, or when looking left/right/back in first person from a car with a roof. The rain flag
/// (0xC81328) is set with a 800-frame hold counter (0x8D5EAC) while `Rain > 0`, then counts down. A
/// wind (0xC812F0) above 1.01 adds sand particles (unless a no-rain zone or `[0xC8132C] > 0`). With `Rain >
/// 0.1` or a non-zero splash level (0xC81410): `ftol(Rain * 5)` drop columns, each at a random
/// angle/radius around the camera (radius up to `max(Rain * 10, 40) / 2`) probed with
/// `ProcessVerticalLine` from z 40 down 40; on a hit `15 - ftol(Rain * -2)` splash particles at the
/// ground (+0.1) jittered by ±15. The splash level eases towards `Rain * 0.2` by 0.0025, is clamped
/// to 0..1 (times 1.0) and drives the alpha of one drizzle particle near the camera (front * 10,
/// jittered by ±20 / ±20 / 7 - 2) moving with the wind (0xC813E0) * 15.
#[hook(addr = 0x72A9A0, conv = cdecl, name = "CWeather::AddRain", expect = "81 EC 84 00 00 00",
       route = "L2", hazards = "x87-transcendental,heap-writes",
       recs = "grove-walk",
       note = "FSIN/FCOS; particles go into the Fx systems' heap; rand sites 0x72ABD5, 0x72ABDE, 0x72ACDD, 0x72AD04, 0x72AD2B, 0x72AE79, 0x72AEA0, 0x72AEC7")]
pub fn add_rain() {
    if cam_no_rain() != 0 || player_no_rain() != 0 {
        return;
    }
    if !x(UNDER_WATERNESS.get()).fcom(X87::zero()).test_any(0x41) {
        return;
    }
    if g::<i32>(0xB72914).read() != 0 {
        return;
    }
    if !find_player_ped(-1).is_null() && rd::<u8>(find_player_ped(-1), 0x2F) != 0 {
        return;
    }
    let cam_pos = || {
        let cm = CAM_ENTITY.get();
        if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) }
    };
    if !x(rd::<f32>(cam_pos(), 8)).fcom(x(k(0x4461_0000))).test_any(0x41) {
        return;
    }
    if camera_looking_lrb_first_person(g(THE_CAMERA)) != 0 {
        let v = find_player_vehicle(-1, 0);
        if !v.is_null() && car_has_roof(v) != 0 {
            return;
        }
    }
    let flag = RAINED_RECENTLY.ptr();
    let hold = STREAM_AFTER_RAIN_TIMER.ptr();
    if !x(RAIN.get()).fcom(X87::zero()).test_any(0x41) {
        flag.write(1);
        hold.write(800);
    } else if flag.read() != 0 {
        if hold.read() > 0 {
            hold.write(hold.read() - 1);
        } else {
            flag.write(0);
            hold.write(800);
        }
    }
    if !x(WIND.get()).fcom(x(k(0x3F81_47AE))).test_any(0x41)
        && cam_no_rain() == 0
        && player_no_rain() == 0
        && !x(UNDER_WATERNESS.get()).fcom(X87::zero()).test_parity(0x41)
    {
        add_sand_storm_particles();
    }
    if x(RAIN.get()).fcom(x(k(0x3DCC_CCCD))).test_any(0x41) && !jp(x(RAIN_HAZE_ALPHA.get()), X87::zero(), 0x44) {
        return;
    }
    let mut cols = X87::from_f32(RAIN.get()).fmul_m(k(0x40A0_0000)).ftol() as u32 as i32;
    let mut r = x(RAIN.get()).fmul_m(k(0x4120_0000));
    if !x(k(0x4220_0000)).fcom(r).test_any(0x41) {
        r = x(k(0x4220_0000));
    }
    let splashes = 15 - (x(RAIN.get()).fmul_m(k(0xC000_0000)).ftol() as u32 as i32);
    if cols > 0 {
        let dist = r.fmul_m(k(0x3F00_0000)).to_f32().to_bits();
        let mut prt = [0u8; 0x40];
        let mut colp = [0u8; 0x2C];
        let mut ent = 0u32;
        while cols != 0 {
            fx_prt_mult_ctor(lp(&mut prt), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3E80_0000), f32::from_bits(0x3CA3_D70A), f32::from_bits(0), f32::from_bits(0x3CF5_C28F));
            let rr = X87::from_f64_exact(random_float_in_range(f32::from_bits(0), f32::from_bits(dist)).to_f64());
            let mut vel = [0f32; 3];
            let rad = rr.to_f32();
            let a = rand_at(0x72_ABD5);
            let angle = if a & 1 != 0 {
                X87::from_i32(rand_at(0x72_ABDE) & 0xFF).fmul_m(k(0x3CC8_F5C3))
            } else {
                X87::from_i32((a & 0xFF) - 0x80).fmul_m(k(0x3BCC_CCCD)).fadd_m(CAM_ORIENTATION.get())
            };
            let px = angle.fsin().fmul_m(rad).fadd_m(rd::<f32>(cam_pos(), 0)).to_f32();
            let py = angle.fcos().fmul_m(rad).fadd_m(rd::<f32>(cam_pos(), 4)).to_f32();
            let mut p: [f32; 3] = [px, py, 40.0];
            let hit = process_vertical_line(lp(&mut p), f32::from_bits(0xC220_0000), lp(&mut colp), lp(&mut ent), 1, 0, 0, 0, 1, 0, GPtr::NULL);
            if hit != 0 {
                let z = x(f32::from_bits(u32::from_le_bytes([colp[8], colp[9], colp[10], colp[11]]))).fadd_m(k(0x3DCC_CCCD)).to_f32();
                let mut n = splashes;
                if n > 0 {
                    loop {
                        let mut q: [f32; 3] = [px, py, z];
                        let jx = X87::from_i32(rand_at(0x72_ACDD)).fmul_m(k(0x3800_0100)).fmul_m(k(0x41F0_0000)).fadd_m(q[0]).fsub_m(k(0x4170_0000));
                        q[0] = jx.to_f32();
                        let jy = X87::from_i32(rand_at(0x72_AD04)).fmul_m(k(0x3800_0100)).fmul_m(k(0x41F0_0000)).fadd_m(q[1]).fsub_m(k(0x4170_0000));
                        q[1] = jy.to_f32();
                        rand_at(0x72_AD2B);
                        fx_add_particle(g::<GPtr<u8>>(0xA9AE30).read(), lp(&mut q), lp(&mut vel), f32::from_bits(0).to_bits(), lp(&mut prt), f32::from_bits(0xBF80_0000).to_bits(), f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
                        n -= 1;
                        if n == 0 {
                            break;
                        }
                    }
                }
            }
            cols -= 1;
        }
    }
    let mut v = x(RAIN_HAZE_ALPHA.get());
    let t = x(RAIN.get()).fmul_m(k(0x3E4C_CCCD));
    if !jp(v, t, 5) {
        v = v.fadd_m(k(0x3B23_D70A));
    }
    if !v.fcom(t).test_any(0x41) {
        v = v.fsub_m(k(0x3B23_D70A));
    }
    if !X87::zero().fcom(v).test_any(0x41) {
        v = X87::zero();
    }
    let w = v.fmul_m(RAIN_HAZE_ALPHA_MULT.get());
    if jp(X87::one(), w, 5) {
        RAIN_HAZE_ALPHA.set(w.to_f32());
    } else {
        RAIN_HAZE_ALPHA.ptr().cast::<u32>().write(0x3F80_0000);
    }
    let mut prt = [0u8; 0x40];
    fx_prt_mult_ctor(lp(&mut prt), f32::from_bits(0x3F66_6666), f32::from_bits(0x3F66_6666), f32::from_bits(0x3F80_0000), f32::from_bits(RAIN_HAZE_ALPHA.ptr().cast::<u32>().read()), f32::from_bits(0x3F80_0000), f32::from_bits(0), f32::from_bits(0x3E4C_CCCD));
    add_wind_particle(lp(&mut prt), [0x72_AE79, 0x72_AEA0, 0x72_AEC7], k(0x4170_0000));
}

/// The particle `AddRain`'s splash tail and `AddSandStormParticles` share: 10 units ahead of the camera along
/// `TheCamera`'s front (0xB6F9AC / 0xB6F9B0, z the camera's), moved by `rand() / 32767 * 40 - 20` in x and y and
/// `* 7 - 2` in z (the three `rand()` return sites), the wind (0xC813E0..) times `wind` as the velocity;
/// `g_fx`'s particle system 0xA9AE1C `AddParticle(pos, vel, 0, mult, -1, 1.2, 0.6, 0)`.
fn add_wind_particle(prt: GPtr<u8>, sites: [u32; 3], wind: f32) {
    let c = sa_world::world::common::cam_pos().cast::<u8>();
    let mut p: [f32; 3] = [
        x(g::<f32>(0xB6F9AC).read()).fmul_m(k(0x4120_0000)).fadd_m(rd::<f32>(c, 0)).to_f32(),
        x(g::<f32>(0xB6F9B0).read()).fmul_m(k(0x4120_0000)).fadd_m(rd::<f32>(c, 4)).to_f32(),
        rd::<f32>(c, 8),
    ];
    p[0] = X87::from_i32(rand_at(sites[0])).fmul_m(k(0x3800_0100)).fmul_m(k(0x4220_0000)).fadd_m(p[0]).fsub_m(k(0x41A0_0000)).to_f32();
    p[1] = X87::from_i32(rand_at(sites[1])).fmul_m(k(0x3800_0100)).fmul_m(k(0x4220_0000)).fadd_m(p[1]).fsub_m(k(0x41A0_0000)).to_f32();
    p[2] = X87::from_i32(rand_at(sites[2])).fmul_m(k(0x3800_0100)).fmul_m(k(0x40E0_0000)).fadd_m(p[2]).fsub_m(k(0x4000_0000)).to_f32();
    let mut wv: [f32; 3] = [
        x(g::<f32>(0xC813E0).read()).fmul_m(wind).to_f32(),
        x(WIND_DIR_Y.get()).fmul_m(wind).to_f32(),
        x(g::<f32>(0xC813E8).read()).fmul_m(wind).to_f32(),
    ];
    fx_add_particle(g::<GPtr<u8>>(0xA9AE1C).read(), lp(&mut p), lp(&mut wv), f32::from_bits(0).to_bits(), prt, f32::from_bits(0xBF80_0000).to_bits(), f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
}

/// `CWeather::AddSandStormParticles()` (0x72A820): a `FxPrtMult_c(0.67, 0.65, 0.55, 0.25, 1.0, 0, 0.2)` and the
/// wind particle 10 units ahead of the camera (the wind times 25), as `AddRain`'s.
#[hook(addr = 0x72A820, conv = cdecl, name = "CWeather::AddSandStormParticles", expect = "83 EC 44 68 CD CC 4C 3E",
       route = "L2", hazards = "heap-writes",
       note = "rand sites 0x72A8AB / 0x72A8D2 / 0x72A8F9; adds a particle to the sand storm system")]
pub fn add_sand_storm_particles() {
    let mut prt = [0u8; 0x40];
    fx_prt_mult_ctor(lp(&mut prt), f32::from_bits(0x3F2B_851F), f32::from_bits(0x3F26_6666), f32::from_bits(0x3F0C_CCCD), f32::from_bits(0x3E80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0), f32::from_bits(0x3E4C_CCCD));
    add_wind_particle(lp(&mut prt), [0x72_A8B0, 0x72_A8D7, 0x72_A8FE], k(0x41C8_0000));
}

pub const HOOKS: &[HookReg] = &[
    HOOK_ADD_RAIN,
    HOOK_CREATE_NUMBER_OF_BIRDS,
    HOOK_BIRDS_UPDATE,
    HOOK_MIRRORS_BEFORE_CONSTRUCT_RENDER_LIST,
    HOOK_MIRRORS_BEFORE_MAIN_RENDER,
    HOOK_ADD_SAND_STORM_PARTICLES,
];
