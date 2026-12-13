//! PORT-CAM-3: the five "Obbe cinema camera" selectors `CCamera::ProcessObbeCinemaCamera{Car, Train,
//! Heli, Plane, Boat}` (0x5267C0 / 0x526950 / 0x526AE0 / 0x526C80 / 0x526E20). One body with a parameter
//! row each (`docs/re/specs/CAM/CCamera.md` 0x5267C0), ported from the 1.0 US bytes (gta-reversed: `assert(0)`).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{g, rd};
use crate::views::Camera;
use sa_core::view::View;
use sa_core::input::CAMERA_ACTIVE_CAM;
use crate::data::{BYTE_B6EC34, STEP};
use sa_core::timer::TIME_MS;

pub use sa_core::bindings::text_get;
pub use sa_core::bindings::hud_set_help_message;
use sa_core::save::CINEY_CAM_MESSAGE_DISPLAYED;
use crate::camera::DID_WE_PROCESS_ANY_CINEMA_CAM;
orig! {
    /// "active camera under water" (0x50B830, cdecl, AL)
    pub fn active_cam_under_water() -> u8 = cdecl 0x50B830 => active_cam_under_water_port;
}

/// One selector's parameters (spec table).
struct Row {
    idx: usize,
    last: usize,
    table: usize,
    n: i32,
    under_water: bool,
    /// car / train outcome (`last = now` always, failure tries `table[N]`); else heli / plane / boat
    car_like: bool,
}

const CAR: Row = Row {
    idx: 0x8CCEEC,
    last: 0xB70120,
    table: 0x8CC828,
    n: 11,
    under_water: false,
    car_like: true,
};
const TRAIN: Row = Row {
    idx: 0x8CCEF0,
    last: 0xB70124,
    table: 0x8CC858,
    n: 6,
    under_water: false,
    car_like: true,
};
const HELI: Row = Row {
    idx: 0x8CCEF4,
    last: 0xB70128,
    table: 0x8CC874,
    n: 7,
    under_water: true,
    car_like: false,
};
const PLANE: Row = Row {
    idx: 0x8CCEF8,
    last: 0xB7012C,
    table: 0x8CC894,
    n: 6,
    under_water: true,
    car_like: false,
};
const BOAT: Row = Row {
    idx: 0x8CCEFC,
    last: 0xB70130,
    table: 0x8CC8B0,
    n: 3,
    under_water: false,
    car_like: false,
};

fn seq(r: &Row, i: i32) -> i32 {
    g::<i32>(r.table + 4 * i as usize).read()
}

/// `idx = (idx + step) % N` (signed `idiv`), `< 0` -> N - 1, `> N - 1` -> 0 (dead).
fn next(r: &Row) -> i32 {
    let s = i32::from(STEP.get());
    let v = s.wrapping_add(g::<i32>(r.idx).read()) % r.n;
    g::<i32>(r.idx).write(v);
    let v = if v < 0 {
        r.n - 1
    } else if v > r.n - 1 {
        0
    } else {
        return v;
    };
    g::<i32>(r.idx).write(v);
    v
}

fn finish(this: GPtr<u8>, idx: i32) {
    let camera = Camera::from(this);
    camera.mode_obbe_cam_is_in_for_car().write(idx);
    DID_WE_PROCESS_ANY_CINEMA_CAM.ptr().cast::<u8>().write(1);
}

fn obbe(this: GPtr<u8>, r: &Row) {
    let camera = Camera::from(this);
    let now = || TIME_MS.get();
    let mut new_cam = false;
    if DID_WE_PROCESS_ANY_CINEMA_CAM.ptr().cast::<u8>().read() == 0 {
        g::<i32>(r.idx).write(-1);
        if CINEY_CAM_MESSAGE_DISPLAYED.ptr().cast::<i8>().read() > 0 && camera.cinema_camera().read_raw() == 0 {
            let c = CINEY_CAM_MESSAGE_DISPLAYED.ptr().cast::<i8>().read().wrapping_sub(1);
            CINEY_CAM_MESSAGE_DISPLAYED.ptr().cast::<i8>().write(c);
            let t = text_get(GPtr::from_addr(0xC1B340), GPtr::from_addr(0x863248));
            hud_set_help_message(t, 1, 0, 0);
        }
        BYTE_B6EC34.set(1);
        if DID_WE_PROCESS_ANY_CINEMA_CAM.ptr().cast::<u8>().read() == 0 {
            new_cam = true;
        }
    }
    if !new_cam {
        new_cam = (r.under_water && active_cam_under_water() != 0)
            || Camera::from(this).is_it_time_for_newcam(seq(r, g::<i32>(r.idx).read()), g::<u32>(r.last).read()) != 0;
    }
    if !new_cam {
        finish(this, g::<i32>(r.idx).read());
        return;
    }
    let i = next(r);
    let mut tries = 0;
    let mut ok = Camera::from(this).try_to_start_new_cam_mode(seq(r, i)) != 0;
    let first = ok;
    while !ok {
        if tries > r.n {
            break;
        }
        let i = next(r);
        tries += 1;
        ok = Camera::from(this).try_to_start_new_cam_mode(seq(r, i)) != 0;
    }
    if r.car_like {
        g::<u32>(r.last).write(now());
        if tries >= r.n {
            g::<i32>(r.idx).write(r.n);
            Camera::from(this).try_to_start_new_cam_mode(seq(r, r.n));
        }
        finish(this, g::<i32>(r.idx).read());
        return;
    }
    if first || tries < r.n {
        let t = now();
        finish(this, g::<i32>(r.idx).read());
        g::<u32>(r.last).write(t);
        return;
    }
    g::<i32>(r.idx).write(r.n);
    if crate::common::active_cam(Camera::from(this)).mode().read() == 0x12 {
        finish(this, r.n);
        return;
    }
    Camera::from(this).try_to_start_new_cam_mode(0x1D);
    g::<u32>(r.last).write(now());
    finish(this, g::<i32>(r.idx).read());
}

#[hook]
impl Camera {
    #[hook(addr = 0x5267C0, conv = thiscall, name = "CCamera::ProcessObbeCinemaCameraCar", expect = "A0 2D EC B6 00 53 56 57 33 FF", this = "CCamera")]
    pub fn process_obbe_cinema_camera_car(self) {
        obbe(self.ptr(), &CAR)
    }

    #[hook(addr = 0x526950, conv = thiscall, name = "CCamera::ProcessObbeCinemaCameraTrain", expect = "A0 2D EC B6 00 53 56 57 33 FF", this = "CCamera")]
    pub fn process_obbe_cinema_camera_train(self) {
        obbe(self.ptr(), &TRAIN)
    }

    #[hook(addr = 0x526AE0, conv = thiscall, name = "CCamera::ProcessObbeCinemaCameraHeli", expect = "A0 2D EC B6 00 53 56 57 33 FF", this = "CCamera")]
    pub fn process_obbe_cinema_camera_heli(self) {
        obbe(self.ptr(), &HELI)
    }

    /// Byte 0xB6EC34 is set before the message test in this copy, the same effect.
    #[hook(addr = 0x526C80, conv = thiscall, name = "CCamera::ProcessObbeCinemaCameraPlane", expect = "A0 2D EC B6 00 53 56 57 33 FF", this = "CCamera")]
    pub fn process_obbe_cinema_camera_plane(self) {
        obbe(self.ptr(), &PLANE)
    }

    #[hook(addr = 0x526E20, conv = thiscall, name = "CCamera::ProcessObbeCinemaCameraBoat", expect = "A0 2D EC B6 00 53 56 57 33 FF", this = "CCamera")]
    pub fn process_obbe_cinema_camera_boat(self) {
        obbe(self.ptr(), &BOAT)
    }
}

/// This module's registrations.
/// "Is the active camera under water" (0x50B830, cdecl, AL; unnamed): the active camera's (`TheCamera.m_nActiveCam`
/// byte 0xB6F081) source position (`CCam` +0x19C) is probed with `CWaterLevel::GetWaterLevel(x, y, z, &level, true,
/// NULL)`; true when there is water and `level >= z` (`test ah, 5; jp`: NaN counts as above).
#[hook(addr = 0x50B830, conv = cdecl, name = "FUN_0050b830", expect = "51 56 0F B6 35 81 F0 B6 00",
       route = "L2", hazards = "uninit-locals", recs = "grove-walk",
       note = "the level local is the pushed ECX until GetWaterLevel writes it")]
pub fn active_cam_under_water_port() -> u8 {
    let idx = CAMERA_ACTIVE_CAM.get();
    let src = GPtr::<u8>::from_addr(0xB6F338 + usize::from(idx) * 0x238);
    let z = rd::<f32>(src, 8);
    let mut level = 0f32;
    if sa_world::bindings::get_water_level(rd::<f32>(src, 0), rd::<f32>(src, 4), z, GPtr::from_raw(&raw mut level).cast(), 1,
                                           GPtr::NULL) == 0 {
        return 0;
    }
    u8::from(sa_math::fpu::ge_or_nan(sa_math::fpu::x(level), sa_math::fpu::x(z)))
}

pub const HOOKS: &[HookReg] = &[
    HOOK_ACTIVE_CAM_UNDER_WATER_PORT,
    HOOK_CAMERA_PROCESS_OBBE_CINEMA_CAMERA_CAR,
    HOOK_CAMERA_PROCESS_OBBE_CINEMA_CAMERA_TRAIN,
    HOOK_CAMERA_PROCESS_OBBE_CINEMA_CAMERA_HELI,
    HOOK_CAMERA_PROCESS_OBBE_CINEMA_CAMERA_PLANE,
    HOOK_CAMERA_PROCESS_OBBE_CINEMA_CAMERA_BOAT,
];

/// This module's globals (none).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
