//! PORT-CAM-3 (helper B): `CCam::Process_FollowCar_SA` (0x5245B0), the in-vehicle third-person camera.
//! Ported from the 1.0 US bytes (0x5245B0-0x5245BD, the `.text` protection fragment 0x407E47 that loads
//! `EDI = this->m_pCamTargetEntity` and returns to 0x5245BD, and the body up to the `ret 0x14` at 0x525E48);
//! `docs/re/specs/CAM/CCam.md` as reading aid (gta-reversed has only a `NOTSA_UNREACHABLE()` stub).
//!
//! x87 values follow the original's stack: a value kept on the stack is an [`X87`], a value the bytes
//! store with `fstp dword` (the frame locals) is an `f32`. Memory and register operands keep their
//! forms (`fadd_m` / `fadd`) and their order. FSIN / FCOS / FPATAN use sa-math's f64 model; `_CIpow`,
//! `_CIasin`, `CPlaceable::GetHeading`, `CGeneral::GetATanOfXY` and the vehicle's `GetHeightAboveRoad`
//! come back from the original through an f64 (a 64-bit ST0 result is rounded to 53 bits first; the
//! documented approximation of the earlier CAM passes).

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use crate::data;
use sa_core::rdata;
use sa_core::mem::GPtr;
use sa_core::timer::{TIME_MS, TIME_STEP};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use sa_world::world::cworld::IGNORE_ENTITY;

use crate::common::{active_cam, f32_of, g, jne, jp, k, rd, the_camera, wr, x, xi};
use sa_stream::views::ColModel;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;
use sa_world::collision::misc::CAM_COLLIDE_WITH_PEDS;

sa_core::globals! {
    list GLOBALS;
    /// The per-vehicle-type camera settings (7 rows of 15 f32, `.data`; row `vt` at `+vt * 0x3C`)
    pub static CAR_CAM_SETTINGS @ 0x8CC600: [u32; 105] = [
        0x3FA66666, 0x3F800000, 0x3ECCCCCD, 0x41200000, 0x41700000, 0x3F000000, 0x3F800000, 0x3F800000,
        0x3F59999A, 0x3E4CCCCD, 0x3D99999A, 0x3D4CCCCD, 0x3F4CCCCD, 0x3F490FDB, 0x3FC6D3F2,
        0x3F8CCCCD, 0x3F800000, 0x3DCCCCCD, 0x41200000, 0x41300000, 0x3F000000, 0x3F800000, 0x3F800000,
        0x3F59999A, 0x3E4CCCCD, 0x3D99999A, 0x3D4CCCCD, 0x3F400000, 0x3F490FDB, 0x3FC6D3F2,
        0x3F8CCCCD, 0x3F800000, 0x3E4CCCCD, 0x41200000, 0x41700000, 0x3D4CCCCD, 0x3D4CCCCD, 0x00000000,
        0x3F666666, 0x3D4CCCCD, 0x3C23D70A, 0x3D4CCCCD, 0x3F800000, 0x3E32B8C3, 0x3F9C61AA,
        0x3F8CCCCD, 0x40600000, 0x3E4CCCCD, 0x41200000, 0x41C80000, 0x3F000000, 0x3F800000, 0x3F800000,
        0x3F400000, 0x3DCCCCCD, 0x3BA3D70A, 0x3E4CCCCD, 0x3F800000, 0x3FC6D3F2, 0x3FC6D3F2,
        0x3FA66666, 0x3F800000, 0x3ECCCCCD, 0x41200000, 0x41700000, 0x3F000000, 0x3F800000, 0x00000000,
        0x3F666666, 0x3D4CCCCD, 0x3BA3D70A, 0x3D4CCCCD, 0x3F800000, 0x3EB2B8C3, 0x3F9C61AA,
        0x3F8CCCCD, 0x3F800000, 0x3E4CCCCD, 0x41200000, 0x40A00000, 0x3F000000, 0x3F800000, 0x3F800000,
        0x3F400000, 0x3DCCCCCD, 0x3BA3D70A, 0x3E4CCCCD, 0x3F800000, 0x3F490FDB, 0x3FC6D3F2,
        0x3F8CCCCD, 0x3F800000, 0x3E4CCCCD, 0x41200000, 0x40A00000, 0x3F000000, 0x3F800000, 0x3F800000,
        0x3F400000, 0x3DCCCCCD, 0x3BA3D70A, 0x3E4CCCCD, 0x3F800000, 0x3EB2B8C3, 0x3F9C61AA,
    ];
    /// The look-height tables by `GetArrPosForVehicleType` slot: zoom 1 (0x8CC41C), zoom 2 / remote
    /// control (0x8CC430), zoom 3 (0x8CC444), 5 f32 each
    pub static CAR_ZOOM_HEIGHTS @ 0x8CC41C: [u32; 15] = [
        0x3DA3D70A, 0x3DA3D70A, 0x3E19999A, 0x3DA3D70A, 0x3DA3D70A,
        0x3D8F5C29, 0x3DA3D70A, 0x3E99999A, 0x3DA3D70A, 0x3DA3D70A,
        0x3D6147AE, 0x3D4CCCCD, 0x3E19999A, 0x3D75C28F, 0x3DA3D70A,
    ];
    /// The stick scale applied twice (0.007)
    pub static CAR_STICK_SCALE @ 0x8CC4A0: f32 = 0.007;
    /// heli up-vector offset (0.6), FOV speed threshold (0.4), FOV decay base (0.98)
    pub static CAR_HELI_FOV @ 0x8CC53C: [u32; 3] = [0x3F19999A, 0x3ECCCCCD, 0x3F7AE148];
    /// The function's `.data` block 0x8CCEA4..0x8CCEEC: 0.0001 (beta filter), `sLastBeta` (-9999),
    /// 0.0001, `sLastAlpha` (-9999), 0.0001, 0.075, 0.0001, 0.05, 0.0035, 0.1, 1.0, 1.2, 1.5, 1.2, 0.3,
    /// 0.4, 0.5, 0.02
    pub static FOLLOW_CAR_K @ 0x8CCEA4: [u32; 18] = [
        0x38D1B717, 0xC61C3C00, 0x38D1B717, 0xC61C3C00, 0x38D1B717, 0x3D99999A, 0x38D1B717, 0x3D4CCCCD,
        0x3B656042, 0x3DCCCCCD, 0x3F800000, 0x3F99999A, 0x3FC00000, 0x3F99999A, 0x3E99999A, 0x3ECCCCCD,
        0x3F000000, 0x3CA3D70A,
    ];
    /// `sPitchDone` (u8): the automatic pitch-back has finished
    pub static FOLLOW_CAR_PITCH_DONE @ 0xB70114: u8 = 0;
    /// `sMouseTimer`: frames left of mouse-look hold
    pub static FOLLOW_CAR_MOUSE_TIMER @ 0xB70118: f32 = 0.0;
    /// `sBlend`: the trailer / bike-passenger blend (0..1)
    pub static FOLLOW_CAR_BLEND @ 0xB7011C: f32 = 0.0;
    /// The target point of the last `Process_FollowCar_SA` (the CVector just before `TheCamera`)
    pub static FOLLOW_CAR_TARGET @ 0xB6F018: [u32; 3] = [0; 3];
    /// `HARRIER_NOZZLE_SWITCH_LIMIT`
    pub(crate) static HARRIER_NOZZLE_SWITCH_LIMIT @ 0x8D33C8: i16 = 0xBB8;
}

/// `.data` addresses inside [`FOLLOW_CAR_K`] / [`CAR_HELI_FOV`].
const K_BETA_EPS: usize = 0x8CCEA4;
const K_HELI_UP: usize = 0x8CC53C;

/// `TheCamera` fields / CCamera statics used here.
const CAR_ZOOM: usize = 0xB6F0DC;
/// `CPad::NewMouseControllerState.m_AmountMoved` x / y
const MOUSE_MOVED_X: usize = 0xB73424;
const MOUSE_MOVED_Y: usize = 0xB73428;
/// `CVehicle::m_bEnableMouseSteering` / `m_bEnableMouseFlying`
const ENABLE_MOUSE_STEERING: usize = 0xC1CC02;
const ENABLE_MOUSE_FLYING: usize = 0xC1CC03;

/// `.rdata` constants: 1.0 (0x858624), 0.0 (0x858B50), 0.5 (0x858B8C), PI (0x858CB8), 2PI (0x858CBC),
/// -PI (0x858CC0), PI/2 (0x858FE4), 70 (0x858CE0), 100 (0x858628), 0.65 (0x858F50), 0.02 (0x858B38),
/// -1.0 (0x858C1C), 0.04 (0x863244), 0.05 (0x858C28), 0.0125 (0x85A5C4), 1/14 (0x859B50), 3/70
/// (0x8631AC), 120 (0x858BB0), -2.0 (0x858B18), 50 (0x858B40).
const K_ONE: u32 = 0x3F80_0000;
const K_ZERO: Global<f32> = sa_core::rdata::ZERO;
const K_HALF: u32 = 0x3F00_0000;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MPI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_HPI: u32 = 0x3FC9_0FDB;
const K_70: u32 = 0x428C_0000;
const K_100: u32 = 0x42C8_0000;
const K_0_65: Global<f32> = sa_core::rdata::THIRTEEN_TWENTIETHS;
const K_0_02: u32 = 0x3CA3_D70A;
const K_M1: u32 = 0xBF80_0000;
const K_0_04: Global<f32> = crate::data::ZERO_POINT_040000003;
const K_0_05: u32 = 0x3D4C_CCCD;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_LR_SCALE: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_UD_SCALE: Global<f32> = crate::data::F32_3D2F8AF9;
const K_120: Global<f32> = crate::data::ONE_HUNDRED_TWENTY;
const K_M2: Global<f32> = sa_core::rdata::MINUS_TWO;
const K_50: Global<f32> = sa_core::rdata::FIFTY;

/// `_CIpow` (st1 ^ st0) and `_CIasin` (ST0 -> ST0)
const CI_POW: usize = 0x822130;
const CI_ASIN: usize = 0x821E70;

pub use sa_world::bindings::aim_weapon_left_right;
pub use sa_world::bindings::aim_weapon_up_down;
pub use crate::bindings::round_decimals;
pub use sa_core::bindings::cross_product;
pub use sa_input::bindings::get_pad;
pub use sa_core::bindings::tm_get_active_task as get_active_task;
pub use sa_core::bindings::vector_dot_product as dot_product;
pub use sa_core::bindings::vector_normalise;
pub use sa_world::bindings::entity_get_col_model as get_col_model;
pub use sa_world::bindings::get_vehicle_appearance;
pub use sa_world::bindings::pad_get_steering_up_down as get_steering_up_down;
pub use sa_world::bindings::placeable_get_heading as get_heading;
pub use sa_core::bindings::get_atan_of_xy;
pub use sa_world::bindings::max_f;
orig! {
    /// `CVehicle::GetHeightAboveRoad()` (vtable slot +0xD4, ST0)
    pub fn v_get_height_above_road(veh: GPtr<u8>) -> f64 = thiscall vslot 0xD4 => unported;
    /// `CTask::GetTaskType()` (vtable slot +0x10)
    pub fn v_get_task_type(task: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

use sa_core::field::gf as d;

/// Row `vt`, column `i` of [`CAR_CAM_SETTINGS`] (`[ebx + 0x8CC600 + 4i]`, `ebx = vt * 0x3C`).
fn c(vt: i32, i: usize) -> f32 {
    d(0x8CC600 + vt as usize * 0x3C + 4 * i)
}

/// `CTimer::ms_fTimeStep`, re-read at every use as the bytes do.
fn ts() -> f32 {
    TIME_STEP.get()
}

/// `_CIpow(base, exp)` (`fld base; fld exp; call _CIpow`).
fn pow(base: f32, exp: f32) -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_binary(
        CI_POW,
        x(base).to_f64(),
        x(exp).to_f64(),
    ))
}

/// `_CIasin(v)` with `v` on the stack.
fn asin(v: X87) -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_unary(CI_ASIN, v.to_f64()))
}

/// `CPed::m_pIntelligence->m_TaskMgr` (`[ped + 0x47C] + 4`).
use sa_world::world::common::task_manager_at as task_manager;

use sa_core::field::ptr_of as vp;

/// `v->x/y/z = FUN_0050a0a0(v->x/y/z, 4)` (each pushed as a dword, stored with `fstp dword`).
fn round_source(src: GPtr<u8>) {
    for o in [0, 4, 8] {
        let r = round_decimals(rd::<u32>(src, o), 4);
        wr::<f32>(src, o, f32_of(X87::from_f64_exact(r)));
    }
}

#[hook]
impl Cam {
    /// Thiscall, `ret 0x14`; the three floats are never read. The vehicle `V` is `this->m_pCamTargetEntity`
    /// (+0x21C); a non-vehicle returns at once. Steps (`docs/re/specs/CAM/CCam.md` numbering): 1. `T =
    /// *target`; the pad (`GetPad(1)` when the driver's ped type is 1); `ApplyVehicleCameraTweaks`. 2.
    /// Camera type `vt` (models 0x1B9/0x1D0/0x234/0x252 -> 5, 0x1D1/0x1F5 -> 6, bikes / quads 1, helis 2,
    /// the Harrier with its nozzle at the switch limit 2, other planes 3 (0x21B: 0), boats 4, else 0); the
    /// zoom distance `Lz = m_fCarZoomSmoothed + C1`; the look height `Lh` from the zoom tables. 3. Length /
    /// height from the col model, the trailer (or bike passenger) blend `sBlend`, the tweak distance /
    /// altitude / angle, the heli up-vector offset, `m_fCaMaxDistance = Lz`, min 3.5. 4. FOV: speed bonus
    /// for cars and bikes, decay `pow(0.98, ts)` above 70, clamp to [70, 100]. 5. Reset (`m_bResetStatics`
    /// / directly behind / in front): angles from the vehicle heading, the target history from the new
    /// front vector. 6. Front from the history, the beta speed from the move direction, `asin(front.z)`,
    /// the slope pitch on slow ground vehicles, the alpha speed, stick / mouse / solicit / auto-pitch
    /// inputs, the `sLastAlpha` / `sLastBeta` jitter filter, the source, the history, `SetColVarsVehicle`,
    /// the collision passes (gCameraDirection 3), and the source rounding to 4 decimals (three times).
    #[hook(addr = 0x5245B0, conv = thiscall, name = "CCam::Process_FollowCar_SA", expect = "83 EC 68 56 8B F1", this = "CCam")]
    pub fn process_follow_car_sa(self, target: GPtr<u8>, _orientation: u32, _speed_var: u32, _speed_var_wanted: u32, keep_angles: u32) {
        let v = self.cam_target_entity().get();
        if rd::<u8>(v.ptr(), 0x36) & 7 != 2 {
            return;
        }
        let zero = x(K_ZERO.get());
        let one = x(k(K_ONE));
        let alpha = || self.vertical_angle().read();
        let beta = || self.horizontal_angle().read();
        let fov = || self.fov().read();
        let mut t: [f32; 3] = [rd::<f32>(target, 0), rd::<f32>(target, 4), rd::<f32>(target, 8)];

        // 1. pad, tweaks
        let mut pad = get_pad(0);
        let drv = rd::<GPtr<u8>>(v.ptr(), 0x460);
        if !drv.is_null() && rd::<i32>(drv, 0x598) == 1 {
            pad = get_pad(1);
        }
        the_camera().apply_vehicle_camera_tweaks(v.ptr());

        // 2. camera type (L24), zoom (Lz, the target argument slot), look height (Lh, L1C)
        let model = v.model_index().read();
        let vt: i32 = match model {
            0x1B9 | 0x1D0 | 0x234 | 0x252 => 5,
            0x1D1 | 0x1F5 => 6,
            _ if rd::<i32>(v.ptr(), 0x590) == 9 => 1,
            _ => match rd::<i32>(v.ptr(), 0x594) {
                2 => 1,
                3 => 2,
                4 if model == 0x208
                    && i32::from(rd::<u16>(v.ptr(), 0x86C))
                        >= i32::from(HARRIER_NOZZLE_SWITCH_LIMIT.get()) =>
                {
                    2
                }
                4 => (i32::from(model == 0x21B) - 1) & 3,
                5 => 4,
                _ => 0,
            },
        };
        let mut lz = f32_of(x(CAR_ZOOM_SMOOTHED.get()).fadd_m(c(vt, 1)));
        let mut arr: i32 = 0;
        let app = get_vehicle_appearance(v.ptr()) as i32;
        the_camera().get_arr_pos_for_vehicle_type(app, GPtr::from_raw(&mut arr));
        let zoom_height = |table: usize| d((table as u32).wrapping_add((arr as u32).wrapping_mul(4)) as usize);
        let mut lh: f32 = 0.0;
        if rd::<u8>(v.ptr(), 0x36) & 0xF8 == 0x40 {
            lh = f32_of(x(zoom_height(0x8CC430)));
        } else {
            match g::<i32>(CAR_ZOOM).read() {
                1 => lh = f32_of(x(zoom_height(0x8CC41C))),
                2 => lh = f32_of(x(zoom_height(0x8CC430))),
                3 => lh = f32_of(x(zoom_height(0x8CC444))),
                _ => {}
            }
        }

        // 3. vehicle length (L38) and height (L18)
        let mut lmaxz = rd::<f32>(get_col_model(v.ptr()), 0x14);
        let cm = get_col_model(v.ptr());
        let mut llen = f32_of(x(ColModel::from(cm).bound_box().min().y().read()).fabs().fdouble());
        if !rd::<GPtr<u8>>(v.ptr(), 0x4C8).is_null() {
            if !jp(x(FOLLOW_CAR_BLEND.get()), one, 0x05) {
                let t1 = x(ts()).fmul_m(ONE_FIFTIETH.get()).fadd_m(FOLLOW_CAR_BLEND.get());
                if jp(one, t1, 0x05) {
                    FOLLOW_CAR_BLEND.set(f32_of(t1));
                } else {
                    FOLLOW_CAR_BLEND.set(k(K_ONE));
                }
            }
            let cv = get_col_model(v.ptr());
            let ct = get_col_model(rd::<GPtr<u8>>(v.ptr(), 0x4C8));
            let dx = x(ColModel::from(ct).bound_box().max().x().read()).fsub_m(ColModel::from(cv).bound_box().min().x().read());
            let dy = x(ColModel::from(ct).bound_box().max().y().read()).fsub_m(ColModel::from(cv).bound_box().min().y().read());
            let dz = x(ColModel::from(ct).bound_box().max().z().read()).fsub_m(ColModel::from(cv).bound_box().min().z().read());
            let len = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
            llen = f32_of(
                len.fmul_m(HALF_8CCEE4.get())
                    .fmul_m(FOLLOW_CAR_BLEND.get())
                    .fadd_m(llen),
            );
            let ctz = x(rd::<f32>(get_col_model(rd::<GPtr<u8>>(v.ptr(), 0x4C8)), 0x14));
            let m = if jne(x(lmaxz), ctz, 0x41) { ctz } else { x(lmaxz) };
            lmaxz = f32_of(m.fsub_m(lmaxz).fmul_m(FOLLOW_CAR_BLEND.get()).fadd_m(lmaxz));
            let tr = rd::<GPtr<u8>>(v.ptr(), 0x4C8);
            let tm = rd::<GPtr<u8>>(tr, 0x14);
            let p = Vector::from(if tm.is_null() {
                tr.byte_add(4)
            } else {
                tm.byte_add(0x30)
            });
            let kk = x(FOLLOW_CAR_BLEND.get()).fmul_m(k(K_HALF));
            let l60 = f32_of(kk.fmul_m(p.x().read()));
            let l64 = f32_of(kk.fmul_m(p.y().read()));
            let kpz = kk.fmul_m(p.z().read());
            let w = one.fsub(kk);
            let txw = x(t[0]).fmul(w);
            let l70 = f32_of(w.fmul_m(t[1]));
            let l74 = f32_of(w.fmul_m(t[2]));
            t[0] = f32_of(txw.fadd_m(l60));
            t[1] = f32_of(x(l70).fadd_m(l64));
            t[2] = f32_of(x(l74).fadd(kpz));
        } else {
            let st = rd::<i32>(v.ptr(), 0x594);
            if st != 9 && st != 2 {
                FOLLOW_CAR_BLEND.set(0.0);
            } else {
                let sb = x(FOLLOW_CAR_BLEND.get());
                if !rd::<GPtr<u8>>(v.ptr(), 0x464).is_null() {
                    if !jp(sb, one, 0x05) {
                        let t1 = x(ts()).fmul_m(ONE_FIFTIETH.get()).fadd_m(FOLLOW_CAR_BLEND.get());
                        if jp(one, t1, 0x05) {
                            FOLLOW_CAR_BLEND.set(f32_of(t1));
                        } else {
                            FOLLOW_CAR_BLEND.set(k(K_ONE));
                        }
                    }
                } else if !jne(sb, zero, 0x41) {
                    let t1 = x(ts()).fmul_m(ONE_FIFTIETH.get()).fsubr_m(FOLLOW_CAR_BLEND.get());
                    if jne(zero, t1, 0x41) {
                        FOLLOW_CAR_BLEND.set(f32_of(t1));
                    } else {
                        FOLLOW_CAR_BLEND.set(0.0);
                    }
                }
                lmaxz = f32_of(
                    x(TWO_FIFTHS.get())
                        .fmul_m(FOLLOW_CAR_BLEND.get())
                        .fadd_m(lmaxz),
                );
            }
        }
        let a = x(TWEAK_DISTANCE.get()).fmul_m(llen);
        lz = f32_of(x(lz).fadd(a));
        let lmin2 = f32_of(a.fmul_m(c(vt, 3)));

        // height of the target point
        let tz: X87;
        if get_vehicle_appearance(v.ptr()) as i32 == 3 && rd::<u8>(v.ptr(), 0x36) & 0xF8 != 0x40 {
            let m = v.matrix().get();
            let ux = x(d(K_HELI_UP)).fmul_m(m.up().x().read());
            let uy = x(d(K_HELI_UP)).fmul_m(m.up().y().read());
            let l68 = f32_of(x(d(K_HELI_UP)).fmul_m(m.up().z().read()));
            let l6c = f32_of(ux.fmul_m(lmaxz));
            let uyl = uy.fmul_m(lmaxz);
            let l74 = f32_of(x(l68).fmul_m(lmaxz));
            t[0] = f32_of(x(l6c).fadd_m(t[0]));
            t[1] = f32_of(uyl.fadd_m(t[1]));
            tz = x(l74).fadd_m(t[2]);
        } else {
            let dd = x(lmaxz).fmul_m(c(vt, 0)).fsub_m(c(vt, 2));
            let l30 = f32_of(dd);
            if !jne(dd, zero, 0x41) {
                tz = x(t[2]).fadd_m(l30);
                lz = f32_of(x(l30).fadd_m(lz));
                lh = f32_of(x(ZERO_POINT_THREE_8CCEDC.get()).fdiv_m(lz).fmul_m(l30).fadd_m(lh));
            } else {
                tz = x(t[2]);
            }
        }
        t[2] = f32_of(x(TWEAK_ALTITUDE.get()).fmul(tz));
        lh = f32_of(x(TWEAK_ANGLE.get()).fadd_m(lh));
        let mut lim = x(c(vt, 4));
        if g::<i32>(CAR_ZOOM).read() == 1 && (vt == 0 || vt == 1) {
            lim = lim.fmul_m(K_0_65.get());
        }
        let lmin = if jne(x(lz), lim, 0x41) { f32_of(lim) } else { lz };

        // 4. FOV
        let reset = self.reset_statics().read_raw();
        self.ca_max_distance().write(lz);
        self.ca_min_distance().write(f32::from_bits(0x4060_0000));
        if reset != 0 {
            self.fov().write(f32::from_bits(K_70));
        } else {
            let st = rd::<i32>(v.ptr(), 0x594);
            if st == 0 || st == 9 {
                let m = v.matrix().get();
                let dot = x(m.forward().z().read())
                    .fmul_m(rd::<f32>(v.ptr(), 0x4C))
                    .fadd(x(m.forward().y().read()).fmul_m(rd::<f32>(v.ptr(), 0x48)))
                    .fadd(x(rd::<f32>(v.ptr(), 0x44)).fmul_m(m.forward().x().read()));
                if !jne(dot, x(FOV_SPEED_THRESHOLD.get()), 0x41) {
                    let dot2 = x(rd::<f32>(v.ptr(), 0x4C))
                        .fmul_m(m.forward().z().read())
                        .fadd(x(rd::<f32>(v.ptr(), 0x48)).fmul_m(m.forward().y().read()))
                        .fadd(x(rd::<f32>(v.ptr(), 0x44)).fmul_m(m.forward().x().read()));
                    let f = dot2.fsub_m(FOV_SPEED_THRESHOLD.get()).fmul_m(ts()).fadd_m(fov());
                    self.fov().write(f32_of(f));
                }
            }
            if !jne(x(fov()), x(rdata::SEVENTY.get()), 0x41) {
                let pw = pow(FOV_DECAY.get(), ts());
                let r = x(fov()).fsub_m(rdata::SEVENTY.get());
                self.fov().write(f32_of(pw.fmul(r).fadd_m(rdata::SEVENTY.get())));
            }
            if !jne(x(fov()), x(rdata::HUNDRED.get()), 0x41) {
                self.fov().write(f32::from_bits(K_100));
            } else if !jp(x(fov()), x(rdata::SEVENTY.get()), 0x05) {
                self.fov().write(f32::from_bits(K_70));
            }
        }

        // 5. reset
        let front = self.front();
        if reset != 0 || CAM_DIRECTLY_BEHIND.get() != 0 || CAM_DIRECTLY_IN_FRONT.get() != 0 {
            let keep = keep_angles as u8;
            self.reset_statics().write(false);
            self.rotating().write(false);
            self.collision_checks_on().write(true);
            let garage = JUST_CAME_OUT_OF_GARAGE.get();
            RESET_OLD_MATRIX.set(1);
            if garage == 0 && keep == 0 {
                self.vertical_angle().write(0.0);
                let m = v.matrix().get();
                let h = if m.is_null() {
                    x(v.placement().heading().read())
                } else {
                    x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read()))
                };
                let b = h.fsub_m(rdata::HALF_PI.get());
                self.horizontal_angle().write(f32_of(b));
                if CAM_DIRECTLY_IN_FRONT.get() != 0 {
                    self.horizontal_angle().write(f32_of(b.fadd_m(K_PI.get())));
                }
            }
            let ca = x(alpha()).fcos();
            self.beta_speed().write(0.0);
            self.alpha_speed().write(0.0);
            self.distance().write(f32::from_bits(0x447A_0000));
            front.x().write(f32_of(x(beta()).fcos().fmul(ca).fchs()));
            front.y().write(f32_of(x(beta()).fsin().fmul(ca).fchs()));
            front.z().write(f32_of(x(alpha()).fsin()));
            let hist = |l: f32, o: isize| {
                let px = x(l).fmul_m(front.x().read());
                let py = x(l).fmul_m(front.y().read());
                let l74 = f32_of(x(l).fmul_m(front.z().read()));
                wr::<f32>(self.ptr(), o, f32_of(x(t[0]).fsub(px)));
                wr::<f32>(self.ptr(), o + 4, f32_of(x(t[1]).fsub(py)));
                wr::<f32>(self.ptr(), o + 8, f32_of(x(t[2]).fsub_m(l74)));
            };
            hist(lmin, 0x1D8);
            self.target_history_time().at(0).write(TIME_MS.get());
            hist(lz, 0x1E4);
            self.current_history_points().write(0);
            if JUST_CAME_OUT_OF_GARAGE.get() == 0 && keep == 0 {
                self.vertical_angle().write(f32_of(x(lh).fchs()));
            }
        }

        // 6. direction, beta speed (L44), asin of front.z (L14)
        front.x().write(f32_of(x(t[0]).fsub_m(self.avec_target_history_pos().at(0).x().read())));
        front.y().write(f32_of(x(t[1]).fsub_m(self.avec_target_history_pos().at(0).y().read())));
        front.z().write(f32_of(x(t[2]).fsub_m(self.avec_target_history_pos().at(0).z().read())));
        vector_normalise(front.ptr().cast::<[f32;3]>());
        let hx = x(t[0]).fsub_m(self.avec_target_history_pos().at(1).x().read());
        let hy = x(t[1]).fsub_m(self.avec_target_history_pos().at(1).y().read());
        let hz = x(t[2]).fsub_m(self.avec_target_history_pos().at(1).z().read());
        let ldist = f32_of(hx.fmul(hx).fadd(hz.fmul(hz)).fadd(hy.fmul(hy)).fsqrt());
        let mut ang = x(front.x().read())
            .fchs()
            .fpatan(x(self.front().y().read()))
            .fsub_m(rdata::HALF_PI.get());
        if !jp(ang, x(K_MPI.get()), 0x05) {
            ang = ang.fadd_m(K_2PI.get());
        }
        let (mvx, mvy) = (x(rd::<f32>(v.ptr(), 0x44)), x(rd::<f32>(v.ptr(), 0x48)));
        let sp = mvx.fmul(mvx).fadd(mvy.fmul(mvy)).fsqrt();
        let mut bm = if !jne(sp, x(k(K_0_02)), 0x41) {
            x(rd::<f32>(v.ptr(), 0x44))
                .fchs()
                .fpatan(x(rd::<f32>(v.ptr(), 0x48)))
                .fsub_m(rdata::HALF_PI.get())
        } else {
            ang
        };
        if !jne(bm, ang.fadd_m(K_PI.get()), 0x41) {
            bm = bm.fsub_m(K_2PI.get());
        } else if !jp(bm, ang.fsub_m(K_PI.get()), 0x05) {
            bm = bm.fadd_m(K_2PI.get());
        }
        let rate = x(ts()).fmul_m(c(vt, 10));
        let lclamp = f32_of(x(ts()).fmul_m(c(vt, 11)));
        let dv = x(rd::<f32>(v.ptr(), 0x4C))
            .fmul_m(front.z().read())
            .fadd(x(rd::<f32>(v.ptr(), 0x48)).fmul_m(front.y().read()))
            .fadd(x(rd::<f32>(v.ptr(), 0x44)).fmul_m(front.x().read()));
        let pfx = dv.fmul_m(front.x().read());
        let l70 = f32_of(dv.fmul_m(front.y().read()));
        let l74 = f32_of(dv.fmul_m(front.z().read()));
        let lx = pfx.fsubr_m(rd::<f32>(v.ptr(), 0x44));
        let ly = x(rd::<f32>(v.ptr(), 0x48)).fsub_m(l70);
        let lzz = x(rd::<f32>(v.ptr(), 0x4C)).fsub_m(l74);
        let ll = f32_of(lx.fmul(lx).fadd(lzz.fmul(lzz)).fadd(ly.fmul(ly)).fsqrt());
        let mut f = rate.fmul_m(ll);
        if !jp(one, f, 0x05) {
            f = one;
        }
        let mut dd = f.fmul(bm.fsub(ang));
        if !jne(dd, x(lclamp), 0x41) {
            dd = x(lclamp);
        } else {
            let n = f32_of(x(lclamp).fchs());
            if !jp(dd, x(n), 0x05) {
                dd = x(n);
            }
        }
        let mut nb = ang.fadd(dd);
        if !jne(nb, x(beta()).fadd_m(K_PI.get()), 0x41) {
            nb = nb.fsub_m(K_2PI.get());
        } else if !jp(nb, x(beta()).fsub_m(K_PI.get()), 0x05) {
            nb = nb.fadd_m(K_2PI.get());
        }
        let dt = if !jne(one, x(ts()), 0x41) { one } else { x(ts()) };
        let lbeta_spd = f32_of(nb.fsub_m(beta()).fdiv(dt));
        let fz = self.front().z().read();
        let in_range = |fz: f32| if jp(one, x(fz), 0x05) { fz } else { k(K_ONE) };
        let clamped = if jp(one, x(fz), 0x05) && !jne(x(rdata::MINUS_ONE.get()), x(fz), 0x41) {
            rdata::MINUS_ONE.get()
        } else {
            in_range(fz)
        };
        let mut lasin = f32_of(asin(x(clamped)));

        // distance (Lz) and the pitch limit (Lup, L28)
        if !jp(x(ldist), x(lz), 0x05) && !jne(x(lz), x(lmin2), 0x41) {
            lz = if !jne(x(lmin2), x(ldist), 0x41) {
                lmin2
            } else {
                ldist
            };
        }
        let mut lup = c(vt, 13);
        let mvz = x(rd::<f32>(v.ptr(), 0x4C));
        let (mvx, mvy) = (x(rd::<f32>(v.ptr(), 0x44)), x(rd::<f32>(v.ptr(), 0x48)));
        let sq = mvx.fmul(mvx).fadd(mvy.fmul(mvy)).fadd(mvz.fmul(mvz));
        if !jp(sq, x(K_0_04.get()), 0x05) {
            let skip = (rd::<i32>(v.ptr(), 0x590) == 9 && rd::<u8>(v.ptr(), 0x804) < 4) || {
                let st = rd::<i32>(v.ptr(), 0x594);
                st == 3 || (st == 4 && rd::<u8>(v.ptr(), 0x960) == 0)
            };
            if !skip {
                slope_pitch(self.into(), v.into(), &t, &mut lup);
            }
        }

        // pitch target (L14) and the alpha step (Lap, L30)
        let s1 = x(lasin).fsub_m(lh);
        lasin = f32_of(s1);
        if !jne(s1, x(lup), 0x41) {
            lasin = lup;
        } else {
            let n = x(c(vt, 14)).fchs();
            if !jp(x(lasin), n, 0x05) {
                lasin = f32_of(n);
            }
        }
        let lclamp2 = f32_of(x(ts()).fmul_m(c(vt, 6)));
        let lap_x = pow(c(vt, 5), ts())
            .fsubr_m(k(K_ONE))
            .fmul(x(lasin).fsub_m(alpha()));
        let mut lap = f32_of(lap_x);
        if !jne(lap_x, x(lclamp2), 0x41) {
            lap = lclamp2;
        } else {
            let n = x(lclamp2).fchs();
            if !jp(x(lap), n, 0x05) {
                lap = f32_of(n);
            }
        }

        // stick input: horizontal (Lh2, L20), vertical (Lv, L10)
        let lr = i32::from(aim_weapon_left_right(pad, GPtr::NULL)).wrapping_neg();
        let mut lh2 = f32_of(xi(lr));
        let ud = i32::from(aim_weapon_up_down(pad, GPtr::NULL));
        let udx = if USE_MOUSE_3RD_PERSON.get() != 0 {
            zero
        } else {
            xi(ud)
        };
        let fv = x(fov()).fmul_m(K_0_0125.get());
        lh2 = f32_of(
            x(lh2)
                .fabs()
                .fmul(fv.fmul_m(K_LR_SCALE.get()))
                .fmul_m(lh2)
                .fmul_m(CAR_STICK_SCALE.get())
                .fmul_m(CAR_STICK_SCALE.get()),
        );
        let mut lv = f32_of(
            udx.fabs()
                .fmul(fv.fmul_m(K_UD_SCALE.get()))
                .fmul(udx)
                .fmul_m(CAR_STICK_SCALE.get())
                .fmul_m(CAR_STICK_SCALE.get()),
        );
        let mut allow_auto = true;
        match model {
            0x1BB | 0x1E6 | 0x196 | 0x20C | 0x250 | 0x208 | 0x20D | 0x212 | 0x213 => lv = 0.0,
            0x234 => {
                lh2 = 0.0;
                lv = 0.0;
            }
            _ if rd::<i32>(v.ptr(), 0x590) == 0 && rd::<u32>(v.ptr(), 0x38C) & 0x20000 != 0 => {
                lh2 = 0.0;
                lv = 0.0;
            }
            _ => allow_auto = false,
        }
        if CAMERA_DIRECTION.get() != 3 {
            lv = 0.0;
            lh2 = 0.0;
        }
        if vt == 0 {
            let s = i32::from(get_steering_up_down(pad));
            if !jne(xi(s).fabs(), x(K_120.get()), 0x41) {
                let drv = rd::<GPtr<u8>>(v.ptr(), 0x460);
                if !drv.is_null() && !get_active_task(task_manager(drv)).is_null() {
                    let task = get_active_task(task_manager(rd::<GPtr<u8>>(v.ptr(), 0x460)));
                    if v_get_task_type(task) != 0x2C0 {
                        let s2 = xi(i32::from(get_steering_up_down(pad)));
                        let f = x(fov()).fmul_m(K_0_0125.get()).fmul_m(K_UD_SCALE.get());
                        lv = f32_of(
                            s2.fabs()
                                .fmul(f)
                                .fmul(s2)
                                .fmul_m(CAR_STICK_SCALE.get())
                                .fmul_m(CAR_STICK_SCALE.get())
                                .fmul_m(k(K_HALF))
                                .fadd_m(lv),
                        );
                    }
                }
            }
        }
        if !jne(x(lv), zero, 0x41) {
            lv = f32_of(x(lv).fmul_m(k(K_HALF)));
        }

        // mouse
        let mut mouse_used = false;
        if USE_MOUSE_3RD_PERSON.get() != 0 && rd::<u16>(pad, 0x10E) == 0 {
            let my2 = f32_of(x(d(MOUSE_MOVED_Y)).fdouble());
            let mx2 = f32_of(x(d(MOUSE_MOVED_X)).fmul_m(K_M2.get()));
            let st = rd::<i32>(v.ptr(), 0x594);
            let en = if st == 4 || st == 3 {
                g::<u8>(ENABLE_MOUSE_FLYING).read()
            } else {
                g::<u8>(ENABLE_MOUSE_STEERING).read()
            };
            let moved = jp(x(mx2), zero, 0x44) || jp(x(my2), zero, 0x44);
            if moved && (rd::<u16>(pad, 0x2C) != 0 || en == 0) {
                let gg = x(fov()).fmul_m(K_0_0125.get());
                lv = f32_of(x(my2).fmul(gg).fmul_m(MOUSE_ACCEL_HORZNTL.get()));
                let h = x(mx2).fmul(gg).fmul_m(MOUSE_ACCEL_HORZNTL.get());
                self.beta_speed().write(0.0);
                self.alpha_speed().write(0.0);
                lh2 = f32_of(h);
                lasin = alpha();
                FOLLOW_CAR_MOUSE_TIMER.set(f32_of(x(ONE_8CCECC.get()).fmul_m(K_50.get())));
                mouse_used = true;
            } else if !jne(x(FOLLOW_CAR_MOUSE_TIMER.get()), zero, 0x41) {
                let al = alpha();
                let tt = f32_of(x(FOLLOW_CAR_MOUSE_TIMER.get()).fsub_m(ts()));
                self.beta_speed().write(0.0);
                self.alpha_speed().write(0.0);
                lv = 0.0;
                lh2 = 0.0;
                lasin = al;
                let r = max_f(f32::from_bits(0), f32::from_bits(tt.to_bits())).to_f64();
                FOLLOW_CAR_MOUSE_TIMER.set(f32_of(X87::from_f64_exact(r)));
                mouse_used = true;
            }
        }

        // passenger soliciting (TASK_COMPLEX_PROSTITUTE_SOLICIT)
        let ps = rd::<GPtr<u8>>(v.ptr(), 0x464);
        if !ps.is_null()
            && !get_active_task(task_manager(ps)).is_null()
            && v_get_task_type(get_active_task(task_manager(rd::<GPtr<u8>>(v.ptr(), 0x464)))) == 0x51D
            && rd::<u8>(get_active_task(task_manager(rd::<GPtr<u8>>(v.ptr(), 0x464))), 0x2D) & 1 != 0
        {
            lv = if !jne(x(lup).fsub_m(ONE_TENTH_8CCEC8.get()), x(alpha()), 0x41) {
                f32_of(x(ts()).fmul_m(ZERO_POINT_ZERO_ZERO_THREE_FIVE.get()))
            } else {
                0.0
            };
        }

        // automatic pitch-back
        if allow_auto {
            let test = if CAMERA_MODE.get() != 0x12 {
                FOLLOW_CAR_PITCH_DONE.set(0);
                true
            } else {
                FOLLOW_CAR_PITCH_DONE.get() == 0
            };
            let mut done = !test;
            if test {
                if !jne(x(lh).fadd_m(alpha()).fabs(), x(k(K_0_05)), 0x41) {
                    lv = f32_of(x(lh).fchs().fsub_m(alpha()).fmul_m(ONE_TWENTIETH_8CCEC0.get()));
                } else {
                    done = true;
                }
            }
            if done {
                FOLLOW_CAR_PITCH_DONE.set(1);
            }
        }
        lv = f32_of(x(lv).fmul_m(c(vt, 12)));
        lh2 = f32_of(x(lh2).fmul_m(c(vt, 12)));

        // beta
        let pw = f32_of(pow(c(vt, 8), ts()));
        let c9 = c(vt, 9);
        let mut xx = x(lh2).fadd_m(lbeta_spd);
        if !jne(xx, x(c9), 0x41) {
            xx = x(c9);
        } else {
            let n = f32_of(x(c9).fchs());
            if !jp(xx, x(n), 0x05) {
                xx = x(n);
            }
        }
        let q = one.fsub_m(pw);
        let q32 = f32_of(q);
        let bs = xx.fmul(q).fadd(x(pw).fmul_m(self.beta_speed().read()));
        self.beta_speed().write(f32_of(bs));
        if !jp(bs.fabs(), x(ONE_TEN_THOUSANDTH_8CCEBC.get()), 0x05) {
            self.beta_speed().write(0.0);
        }
        let inc = if mouse_used {
            x(lh2)
        } else {
            x(ts()).fmul_m(self.beta_speed().read())
        };
        self.horizontal_angle().write(f32_of(inc.fadd_m(beta())));
        if JUST_CAME_OUT_OF_GARAGE.get() != 0 {
            let a = X87::from_f64_exact(get_atan_of_xy(front.x().read(), front.y().read()));
            self.horizontal_angle().write(f32_of(a.fadd_m(K_PI.get())));
        }
        self.clip_beta();

        // extra pitch-down when the target is behind the history
        if vt <= 1 && !jp(x(lasin), x(alpha()), 0x05) && !jne(x(ldist), x(lz), 0x01) {
            let wheels = match rd::<i32>(v.ptr(), 0x590) {
                0 => Some(rd::<u8>(v.ptr(), 0x960)),
                9 => Some(rd::<u8>(v.ptr(), 0x804)),
                _ => None,
            };
            if wheels.is_some_and(|n| n > 1) {
                lv = f32_of(x(lasin).fsub_m(alpha()).fmul_m(ZERO_POINT_ZERO_SEVEN_FIVE.get()).fadd_m(lv));
            }
        }

        // alpha
        let asp = x(q32).fmul_m(lv).fadd(x(pw).fmul_m(self.alpha_speed().read()));
        let as32 = f32_of(asp);
        self.alpha_speed().write(as32);
        let mut lim = x(c9);
        if !jne(x(lv), zero, 0x41) {
            lim = lim.fmul_m(k(K_HALF));
        }
        if !jne(x(as32), lim, 0x41) {
            self.alpha_speed().write(f32_of(lim));
        } else {
            let n = lim.fchs();
            if !jp(x(as32), n, 0x05) {
                self.alpha_speed().write(f32_of(n));
            }
        }
        if !jp(x(self.alpha_speed().read()).fabs(), x(ONE_TEN_THOUSANDTH_8CCEB4.get()), 0x05) {
            self.alpha_speed().write(0.0);
        }
        let add = if mouse_used {
            lasin = f32_of(x(lv).fadd_m(lasin));
            x(lv)
        } else {
            lasin = f32_of(x(ts()).fmul_m(self.alpha_speed().read()).fadd_m(lasin));
            x(lap)
        };
        self.vertical_angle().write(f32_of(add.fadd_m(alpha())));
        if !jne(x(alpha()), x(lup), 0x41) {
            self.vertical_angle().write(lup);
            self.alpha_speed().write(0.0);
        } else {
            let n = x(c(vt, 14)).fchs();
            if !jne(n, x(alpha()), 0x41) {
                self.vertical_angle().write(f32_of(n));
                self.alpha_speed().write(0.0);
            }
        }

        // jitter filter
        if !jp(x(LAST_ALPHA_8CCEB0.ptr().cast::<f32>().read()).fsub_m(alpha()).fabs(), x(ONE_TEN_THOUSANDTH_8CCEAC.get()), 0x05) {
            self.vertical_angle().write(f32::from_bits(LAST_ALPHA_8CCEB0.get()));
        }
        let lb = x(LAST_BETA_8CCEA8.ptr().cast::<f32>().read()).fsub_m(beta());
        LAST_ALPHA_8CCEB0.set(self.vertical_angle().read().to_bits());
        if !jp(lb.fabs(), x(d(K_BETA_EPS)), 0x05) {
            self.horizontal_angle().write(f32::from_bits(LAST_BETA_8CCEA8.get()));
        }

        // front, source, history
        let ca = x(alpha()).fcos();
        LAST_BETA_8CCEA8.set(self.horizontal_angle().read().to_bits());
        front.x().write(f32_of(x(beta()).fcos().fmul(ca).fchs()));
        front.y().write(f32_of(x(beta()).fsin().fmul(ca).fchs()));
        front.z().write(f32_of(x(alpha()).fsin()));
        let source = self.source();
        round_source(source.ptr());
        self.get_vectors_ready_for_rw();
        CAM_DIRECTLY_BEHIND.set(0);
        CAM_DIRECTLY_IN_FRONT.set(0);
        let px = x(lz).fmul_m(front.x().read());
        let py = x(lz).fmul_m(front.y().read());
        let l74 = f32_of(x(lz).fmul_m(front.z().read()));
        source.x().write(f32_of(x(t[0]).fsub(px)));
        source.y().write(f32_of(x(t[1]).fsub(py)));
        source.z().write(f32_of(x(t[2]).fsub_m(l74)));
        lasin = f32_of(x(lasin).fadd_m(lh));
        for (i, o) in [0x148, 0x14C, 0x150].into_iter().enumerate() {
            wr::<f32>(self.ptr(), o, t[i]);
        }
        let ca2 = f32_of(x(lasin).fcos());
        for o in [0, 4, 8] {
            wr::<u32>(self.ptr(), 0x1F0 + o, rd::<u32>(self.ptr(), 0x1D8 + o));
        }
        let fxp = f32_of(x(beta()).fcos().fmul_m(ca2).fchs());
        let fyp = x(beta()).fsin().fmul_m(ca2).fchs();
        let sz = x(lasin).fsin();
        let sz32 = f32_of(sz);
        self.avec_target_history_pos().at(0).x().write(f32_of(x(t[0]).fsub_m(f32_of(x(fxp).fmul_m(lmin)))));
        self.avec_target_history_pos().at(0).y().write(f32_of(x(t[1]).fsub_m(f32_of(fyp.fmul_m(lmin)))));
        self.avec_target_history_pos().at(0).z().write(f32_of(x(t[2]).fsub(sz.fmul_m(lmin))));
        self.avec_target_history_pos().at(1).x().write(f32_of(x(t[0]).fsub_m(f32_of(x(fxp).fmul_m(lz)))));
        self.avec_target_history_pos().at(1).y().write(f32_of(x(t[1]).fsub_m(f32_of(fyp.fmul_m(lz)))));
        self.avec_target_history_pos().at(1).z().write(f32_of(x(t[2]).fsub(x(sz32).fmul_m(lz))));

        // collision
        Camera::set_col_vars_vehicle(vt, g::<i32>(CAR_ZOOM).read());
        if CAMERA_DIRECTION.get() == 3 {
            IGNORE_ENTITY.set(v.ptr());
            EXTRA_ENTITIES_COUNT.set(0);
            the_camera().camera_vehicle_mode_special_cases(v.ptr());
            if rd::<u8>(v.ptr(), 0x429) & 4 != 0 {
                CAM_BYTE_9655E5.set(1);
            }
            Camera::camera_col_det_and_react(source.ptr(), vp(&mut t));
            the_camera().improve_near_clip(v.into(), GPtr::NULL, source.into(), vp(&mut t));
            IGNORE_ENTITY.set(GPtr::NULL);
            round_source(source.ptr());
        }
        CAM_DIRECTLY_BEHIND.set(0);
        CAM_DIRECTLY_IN_FRONT.set(0);
        round_source(source.ptr());
        self.get_vectors_ready_for_rw();
        FOLLOW_CAR_TARGET.set(t.map(f32::to_bits));
    }
}

/// The slope pitch of `Process_FollowCar_SA` (0x52512D-0x525364): with `R = normalise(fwd x (0,0,1))`
/// and `U = normalise(R x fwd)`, only when `U . front > 0`:
/// `Lrel = (T.z - pos.z) + GetHeightAboveRoad()`; `A = asin(|sin(beta - (heading - PI/2))|)`;
/// `Bc = atan2(cm.max.x, -cm.min.y)`; `Rr = A > Bc ? (1.2 + max.x) / cos(max(0, PI/2 - A))
/// : (1.5 - min.y) / cos(A)`; `Lup = cos(beta - (heading - PI/2)) * atan2(fwd.z, |fwd.xy|) +
/// atan2(Lrel, Rr * 1.2)`, plus the roll term for automobiles with more than one wheel on the ground
/// and `|turnSpeed . fwd| < 0.05`. The matrix pointer is used without a null check from 0x525263 on.
fn slope_pitch(this: GPtr<u8>, v: GPtr<u8>, t: &[f32; 3], lup: &mut f32) {
    let cam = Cam::from(this);
    let zero = x(K_ZERO.get());
    let beta = || cam.horizontal_angle().read();
    let front = this.byte_add(0x190);
    let mut zup: [f32; 3] = [0.0, 0.0, 1.0];
    let mut rr: [f32; 3] = [0.0; 3];
    let mut uu: [f32; 3] = [0.0; 3];
    cross_product(vp(&mut rr), rd::<GPtr<u8>>(v, 0x14).byte_add(0x10), vp(&mut zup));
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut rr)));
    cross_product(vp(&mut uu), vp(&mut rr), rd::<GPtr<u8>>(v, 0x14).byte_add(0x10));
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut uu)));
    let ud = x(uu[1])
        .fmul_m(Vector::from(front).y().read())
        .fadd(x(uu[2]).fmul_m(Vector::from(front).z().read()))
        .fadd(x(uu[0]).fmul_m(Vector::from(front).x().read()));
    if jne(ud, zero, 0x41) {
        return;
    }
    let cm = get_col_model(v);
    let h = X87::from_f64_exact(v_get_height_above_road(v));
    let m = Matrix::from(rd::<GPtr<u8>>(v, 0x14));
    let p = if m.is_null() {
        v.byte_add(4)
    } else {
        m.pos().ptr()
    };
    let lrel = f32_of(x(t[2]).fsub_m(rd::<f32>(p, 8)).fadd(h));
    let s = X87::from_f64_exact(get_heading(v))
        .fsub_m(rdata::HALF_PI.get())
        .fsubr_m(beta())
        .fsin()
        .fabs();
    let a = asin(s);
    let bc = x(ColModel::from(cm).bound_box().max().x().read()).fpatan(x(ColModel::from(cm).bound_box().min().y().read()).fchs());
    let rr_ = if !jne(a, bc, 0x41) {
        let num = f32_of(x(ONE_POINT_TWO_8CCED8.get()).fadd_m(ColModel::from(cm).bound_box().max().x().read()));
        let arg = f32_of(x(rdata::HALF_PI.get()).fsub(a));
        X87::from_f64_exact(max_f(f32::from_bits(0), f32::from_bits(arg.to_bits())).to_f64()).fcos().fdivr_m(num)
    } else {
        let num = x(ONE_AND_A_HALF.get()).fsub_m(ColModel::from(cm).bound_box().min().y().read());
        num.fdiv(a.fcos())
    };
    let l30 = f32_of(rr_);
    let fy = m.forward().y().read();
    let fx = m.forward().x().read();
    let c1 = X87::from_f64_exact(get_heading(v))
        .fsub_m(rdata::HALF_PI.get())
        .fsubr_m(beta())
        .fcos();
    let pitch = x(m.forward().z().read()).fpatan(x(fx).fmul_m(fx).fadd(x(fy).fmul_m(fy)).fsqrt());
    let at = x(lrel).fpatan(x(l30).fmul_m(ONE_AND_ONE_FIFTH.get()));
    *lup = f32_of(c1.fmul(pitch).fadd(at));
    if rd::<i32>(v, 0x590) != 0 || rd::<u8>(v, 0x960) <= 1 {
        return;
    }
    let dp = X87::from_f64_exact(dot_product(v.byte_add(0x50), m.forward().ptr()).to_f64()).fabs();
    if jp(dp, x(k(K_0_05)), 0x05) {
        return;
    }
    let ry = m.right().y().read();
    let rx = m.right().x().read();
    let c2 = X87::from_f64_exact(get_heading(v))
        .fsub_m(rdata::HALF_PI.get())
        .fsubr_m(beta())
        .fadd_m(rdata::HALF_PI.get())
        .fcos();
    let roll = x(m.right().z().read()).fpatan(x(rx).fmul_m(rx).fadd(x(ry).fmul_m(ry)).fsqrt());
    *lup = f32_of(c2.fmul(roll).fadd_m(*lup));
}

pub use crate::bindings::get_look_behind_for_ped;
pub use sa_pop::bindings::get_look_behind_for_car;
pub use sa_pop::bindings::pad_get_look_left as get_look_left;
pub use sa_pop::bindings::pad_get_look_right as get_look_right;
pub use sa_world::bindings::placeable_allocate_matrix as allocate_matrix;
pub use sa_stream::bindings::simple_transform_update_matrix;

/// `TheCamera.m_bTransitionState` (+0x58) and `m_bUseTransitionBeta` (+0x37).
const TRANSITION_STATE: usize = 0xB6F080;

/// The inlined angle wrap of `RotCamIfInFrontCar`: while `d > pi` subtract 2 pi (only entered when
/// `d > pi`), then while `d < -pi` add 2 pi, on the x87 stack (`test ah,0x41` / `test ah,5`).
fn wrap_pi(mut d: X87) -> X87 {
    if !jne(d, x(K_PI.get()), 0x41) {
        loop {
            d = d.fsub_m(K_2PI.get());
            if jne(d, x(K_PI.get()), 0x41) {
                break;
            }
        }
    }
    if !jp(d, x(K_MPI.get()), 0x05) {
        loop {
            d = d.fadd_m(K_2PI.get());
            if jp(d, x(K_MPI.get()), 0x05) {
                break;
            }
        }
    }
    d
}

/// `this` is `TheCamera`'s active cam (`&m_aCams[m_nActiveCam]`, re-read at every test).
fn is_active(this: GPtr<u8>) -> bool {
    active_cam(the_camera()).ptr().addr() == this.addr()
}

#[hook]
impl Cam {
    /// Thiscall, `ret 8`, AL. Non-vehicles return 0. The vehicle's matrix is allocated when missing;
    /// `forward` = `fwd . moveSpeed > 0.1` (z + y first); when `|moveSpeed.xy|^2 > 0.0036` the orientation
    /// argument becomes `atan2(-v.x, v.y) - pi/2` (stored f32). `dist` = the flat source-target distance
    /// (f32); `d = wrap(orientation - beta)`; `|d| > 0.349`, `forward` and no transition set
    /// `m_bFixingBeta` (+4). No look button (behind for car / ped, left, right, each with its own
    /// `GetPad(0)`) and `m_nDirectionWasLooking != 3` set `m_bCamDirectlyBehind`. Without fixing beta,
    /// transition beta, directly behind and in front: return 0. Otherwise, when fixing beta or (one of the
    /// three flags `== 1` and this is the active cam): `WellBufferMe(orientation, &beta, &betaSpeed, 0.1,
    /// 0.003, true)`, beta from the flags (behind: the orientation; in front: + pi; transition:
    /// `m_fTransitionBeta` +0x9C), `source.xy = target.xy - -(cos|sin(beta) * dist)`, and
    /// `|wrap(orientation - beta)| < 0.0349` clears fixing beta. Then both direction flags are cleared and
    /// 1 returned.
    #[hook(addr = 0x50A4F0, conv = thiscall, name = "CCam::RotCamIfInFrontCar", expect = "83 EC 10 55 56 8B F1", this = "CCam")]
    pub fn rot_cam_if_in_front_car(self, target: GPtr<u8>, orientation: u32) -> u8 {
        let vector = Vector::from(target);
        let v = self.cam_target_entity().get();
        if rd::<u8>(v.ptr(), 0x36) & 7 != 2 {
            return 0;
        }
        if v.matrix().get().is_null() {
            allocate_matrix(v.ptr().into());
            simple_transform_update_matrix(v.placement().into(), v.matrix().get().into());
        }
        let m = v.matrix().get();
        let dot = x(m.forward().z().read())
            .fmul_m(rd::<f32>(v.ptr(), 0x4C))
            .fadd(x(m.forward().y().read()).fmul_m(rd::<f32>(v.ptr(), 0x48)))
            .fadd(x(m.forward().x().read()).fmul_m(rd::<f32>(v.ptr(), 0x44)));
        let forward = !jne(dot, x(rdata::ONE_TENTH.get()), 0x41);
        let (sx, sy) = (rd::<f32>(v.ptr(), 0x44), rd::<f32>(v.ptr(), 0x48));
        let mut ori = f32::from_bits(orientation);
        if !jne(x(sx).fmul_m(sx).fadd(x(sy).fmul_m(sy)), x(data::ZERO_POINT_0036.get()), 0x41) {
            ori = f32_of(x(sx).fchs().fpatan(x(sy)).fsub_m(rdata::HALF_PI.get()));
        }
        let dx = x(self.source().x().read()).fsub_m(vector.x().read());
        let dy = x(self.source().y().read()).fsub_m(vector.y().read());
        let dist = f32_of(dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt());
        let beta = || self.horizontal_angle().read();
        let d = wrap_pi(x(ori).fsub_m(beta()));
        if !jne(d.fabs(), x(data::ZERO_POINT_34906578.get()), 0x41) && forward && g::<u8>(TRANSITION_STATE).read() == 0 {
            self.fixing_beta().write(true);
        }
        let looking = get_look_behind_for_car(get_pad(0)) != 0
            || get_look_behind_for_ped(get_pad(0)) != 0
            || get_look_left(get_pad(0)) != 0
            || get_look_right(get_pad(0)) != 0;
        let behind = if !looking && (self.direction_was_looking().read() as i32) != 3 {
            CAM_DIRECTLY_BEHIND.set(1);
            1
        } else {
            CAM_DIRECTLY_BEHIND.get()
        };
        let fixing = self.fixing_beta().read_raw();
        let in_front = CAM_DIRECTLY_IN_FRONT.get();
        if fixing == 0 && CAMERA_37.get() == 0 && behind == 0 && in_front == 0 {
            return 0;
        }
        let requested =
            (behind == 1 || in_front == 1 || CAMERA_37.get() == 1) && is_active(self.ptr());
        if fixing != 0 || requested {
            let bp = self.horizontal_angle().ptr().cast::<f32>();
            Cam::well_buffer_me(ori, bp, self.beta_speed().ptr().cast::<f32>(), rdata::ONE_TENTH.get(), k(0x3B44_9BA6), 1);
            if CAM_DIRECTLY_BEHIND.get() == 1 && is_active(self.ptr()) {
                self.horizontal_angle().write(ori);
            }
            if CAM_DIRECTLY_IN_FRONT.get() == 1 && is_active(self.ptr()) {
                self.horizontal_angle().write(f32_of(x(ori).fadd_m(K_PI.get())));
            }
            if CAMERA_37.get() != 0 && is_active(self.ptr()) {
                self.horizontal_angle().write(self.transition_beta().read());
            }
            let a = x(beta()).fcos().fmul_m(dist).fchs();
            let b = x(beta()).fsin().fmul_m(dist).fchs();
            self.source().x().write(f32_of(x(vector.x().read()).fsub(a)));
            self.source().y().write(f32_of(x(vector.y().read()).fsub(b)));
            let d2 = wrap_pi(x(ori).fsub_m(beta()));
            if !jp(d2.fabs(), x(data::TWO_DEGREES.get()), 0x05) {
                self.fixing_beta().write(false);
            }
        }
        CAM_DIRECTLY_BEHIND.set(0);
        CAM_DIRECTLY_IN_FRONT.set(0);
        1
    }
}
pub use sa_core::bindings::entity_update_rp_hanim as update_rp_hanim;
pub use sa_world::bindings::entity_update_rw_frame as update_rw_frame;
pub use sa_world::bindings::get_task_swim;
pub use sa_core::bindings::ped_get_bone_position;
pub use sa_world::bindings::ped_set_ped_position_in_car;
pub use sa_world::bindings::placeable_get_matrix as get_matrix;
pub use sa_world::bindings::update_rw_matrix;
pub use sa_core::bindings::rw_camera_set_near_clip_plane;
pub use sa_world::bindings::intel_get_task_hold as get_task_hold;
pub use sa_world::bindings::vector_add_assign;
pub use sa_world::bindings::vector_scale as vec_s_mul;
orig! {
    /// `CCullZones::Cam1stPersonForPlayer()` (0x72DD40, AL)
    pub fn cam_1st_person_for_player() -> u8 = cdecl 0x72DD40 => unported;
}

/// `Scene.m_pRwCamera`
const SCENE_CAMERA: usize = 0xC1703C;
/// `TheCamera.m_nPedZoom` (i32), `m_fPedZoomSmoothed`
const PED_ZOOM: usize = 0xB6F0F0;
/// `TheCamera.m_pExtraEntity[]` (after the count 0xB6FC70)
const EXTRA_ENTITIES: usize = 0xB6FC74;

use sa_world::world::common::entity_pos as pos_of;

/// The inlined `GetMatrix()`: allocates the matrix from the placement when missing.
fn ensure_matrix(e: GPtr<u8>) {
    if rd::<GPtr<u8>>(e, 0x14).is_null() {
        allocate_matrix(e.into());
        simple_transform_update_matrix(e.byte_add(4), rd::<GPtr<u8>>(e, 0x14));
    }
}

use sa_core::field::copy3;
use crate::views::{Cam, Camera};
use sa_core::views::{Matrix, Vector};
use sa_core::view::View;
use crate::data::{CAMERA_37, CAMERA_DIRECTION, CAMERA_MODE, CAM_BYTE_9655E5, CAM_DIRECTLY_BEHIND, CAM_DIRECTLY_IN_FRONT, CAR_ZOOM_SMOOTHED, EXTRA_ENTITIES_COUNT, FOV_DECAY, FOV_SPEED_THRESHOLD, HALF_8CCEE4, JUST_CAME_OUT_OF_GARAGE, LAST_ALPHA_8CCEB0, LAST_BETA_8CCEA8, ONE_8CCECC, ONE_AND_A_HALF, ONE_POINT_TWO_8CCED8, ONE_TENTH_8CCEC8, ONE_TEN_THOUSANDTH_8CCEAC, ONE_TEN_THOUSANDTH_8CCEB4, ONE_TEN_THOUSANDTH_8CCEBC, ONE_TWENTIETH_8CCE50, ONE_TWENTIETH_8CCEC0, PED_ZOOM_SMOOTHED, RESET_OLD_MATRIX, TWEAK_ALTITUDE, TWEAK_ANGLE, TWEAK_DISTANCE, UNKNOWN_8CC498, UNKNOWN_8CC49C, ZERO_POINT_THREE_8CCEDC, ZERO_POINT_ZERO_SEVEN_FIVE, ZERO_POINT_ZERO_ZERO_THREE_FIVE};
use sa_core::rdata::{ONE_FIFTH, ONE_FIFTIETH, ONE_AND_ONE_FIFTH, TWO, TWO_FIFTHS};
use sa_input::pad::USE_MOUSE_3RD_PERSON;

/// `v[i] = f32(a[i] - b[i])` for x, y, z (each `fld; fsub; fstp` through a local).
fn sub3(v: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) {
    let r = [0isize, 4, 8].map(|o| f32_of(x(rd::<f32>(a, o)).fsub_m(rd::<f32>(b, o))));
    for (i, f) in r.into_iter().enumerate() {
        wr::<f32>(v, 4 * i as isize, f);
    }
}

/// `src += dir * s` as the bytes do it: x and y products kept on the stack, z stored f32 first.
fn add_scaled(src: GPtr<u8>, dir: Vector, s: f32) {
    let px = x(dir.x().read()).fmul_m(s);
    let py = x(dir.y().read()).fmul_m(s);
    let pz = f32_of(x(dir.z().read()).fmul_m(s));
    wr::<f32>(src, 0, f32_of(px.fadd_m(rd::<f32>(src, 0))));
    wr::<f32>(src, 4, f32_of(py.fadd_m(rd::<f32>(src, 4))));
    wr::<f32>(src, 8, f32_of(x(pz).fadd_m(rd::<f32>(src, 8))));
}

/// `src -= dir * s` (x and y `fsub st(i)`, z the f32-stored product).
fn sub_scaled(src: GPtr<u8>, dir: Vector, s: f32) {
    let px = x(dir.x().read()).fmul_m(s);
    let py = x(dir.y().read()).fmul_m(s);
    let pz = f32_of(x(dir.z().read()).fmul_m(s));
    wr::<f32>(src, 0, f32_of(x(rd::<f32>(src, 0)).fsub(px)));
    wr::<f32>(src, 4, f32_of(x(rd::<f32>(src, 4)).fsub(py)));
    wr::<f32>(src, 8, f32_of(x(rd::<f32>(src, 8)).fsub_m(pz)));
}

/// `v = -v` (each `fld; fchs; fstp`).
fn negate3(v: GPtr<u8>) {
    let r = [0isize, 4, 8].map(|o| f32_of(x(rd::<f32>(v, o)).fchs()));
    for (i, f) in r.into_iter().enumerate() {
        wr::<f32>(v, 4 * i as isize, f);
    }
}

#[hook]
impl Cam {
    /// Three cases by mode (+0xC, a word) and target type:
    /// - car (modes 0x12 / 0x16 / 3, vehicle target): `m_bLookingBehind` (+7); the point is the last
    ///   `Process_FollowCar_SA` target 0xB6F018; source = point + (fwd + (0,0,0.2)) * dist (dist =
    ///   `m_fCaMaxDistance` in mode 0x12, else 15.5), with the collision passes (ignore entity, special
    ///   cases, `CameraColDetAndReact`, front = pos - source, `ImproveNearClip`).
    /// - first person in a vehicle (mode 0x10): near clip 0.05; front = normalised fwd; boats lower the
    ///   source by 0.5; appearance 2 (bike): source += front * 2.3, front reversed, vectors for RW;
    ///   appearance 3: front = up * -1, up = fwd, source += front * 0.25; others: source += front * 0.25,
    ///   front reversed.
    /// - ped: source direction `(-cos beta, -sin beta, 0)` lifted by the ped's +0x578 vector and 0.3,
    ///   normalised, scaled by `max(2.0 + m_fPedZoomSmoothed, 0.6)` from the ped position; swimming pulls
    ///   it back; the per-zoom heights; ducking, the held entity as an extra entity, the collision flags
    ///   0x8A5B14 / 15 / 17, `CameraColDetAndReact`, front, `ImproveNearClip`, near clip 0.05 at zoom 1.
    ///
    /// Every case starts with `front = pos - source` and ends with `GetVectorsReadyForRW`; returns 1, or 0
    /// (nothing changed) when no case applies.
    #[hook(addr = 0x520690, conv = thiscall, name = "CCam::LookBehind", expect = "83 EC 3C 53 57 8B F9", this = "CCam")]
    pub fn look_behind(self) -> u8 {
        let tgt = || self.cam_target_entity().get();
        let mode = self.mode().read();
        let car = (mode == 0x12 || mode == 0x16 || mode == 3) && rd::<u8>((tgt()).ptr(), 0x36) & 7 == 2;
        let e = tgt();
        let ty = rd::<u8>(e.ptr(), 0x36) & 7;
        let ped = ty == 3;
        let first = mode == 0x10 && ty == 2;
        if !car && !first && !ped {
            return 0;
        }
        let pp = pos_of(e.ptr());
        let mut p: [f32; 3] = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)];
        let source = self.source();
        let front = self.front();
        sub3(front.into(), pos_of(e.ptr()), source.into());
        if car {
            p = FOLLOW_CAR_TARGET.get().map(f32::from_bits);
            self.looking_behind().write(true);
            let dist = if mode == 0x12 {
                self.ca_max_distance().read()
            } else {
                k(0x4178_0000)
            };
            ensure_matrix(e.ptr());
            copy3(source.ptr(), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x10));
            source.z().write(f32_of(x(source.z().read()).fadd_m(rdata::ONE_FIFTH.get())));
            let ax = x(dist).fmul_m(source.x().read());
            let ay = x(dist).fmul_m(source.y().read());
            let l48 = f32_of(x(dist).fmul_m(source.z().read()));
            source.x().write(f32_of(x(p[0]).fadd(ax)));
            source.y().write(f32_of(x(p[1]).fadd(ay)));
            let mut c = p;
            source.z().write(f32_of(x(l48).fadd_m(p[2])));
            IGNORE_ENTITY.set((tgt()).ptr());
            EXTRA_ENTITIES_COUNT.set(0);
            the_camera().camera_vehicle_mode_special_cases((tgt()).ptr());
            Camera::camera_col_det_and_react(source.ptr(), vp(&mut c));
            sub3(front.into(), pos_of((tgt()).ptr()), source.into());
            self.get_vectors_ready_for_rw();
            the_camera().improve_near_clip(tgt().into(), GPtr::NULL, source.into(), vp(&mut c));
            IGNORE_ENTITY.set(GPtr::NULL);
        }
        if first {
            self.looking_behind().write(true);
            rw_camera_set_near_clip_plane(g::<GPtr<u8>>(SCENE_CAMERA).read(), rdata::ONE_TWENTIETH.get());
            let e = tgt();
            ensure_matrix(e.ptr());
            copy3(front.ptr(), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x10));
            vector_normalise(front.ptr().cast::<[f32;3]>());
            let e = tgt();
            if rd::<i32>(e.ptr(), 0x590) == 5 {
                source.z().write(f32_of(x(source.z().read()).fsub_m(rdata::HALF.get())));
            }
            if get_vehicle_appearance(e.ptr()) as i32 == 2 {
                add_scaled(source.ptr(), front, rdata::TWO_AND_THREE_TENTHS.get());
                negate3(front.ptr());
                self.get_vectors_ready_for_rw();
            } else if get_vehicle_appearance((tgt()).ptr()) as i32 == 3 {
                let e = tgt();
                ensure_matrix(e.ptr());
                let up = rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x20);
                let e = tgt();
                let r = [0isize, 4, 8].map(|o| f32_of(x(rd::<f32>(up, o)).fmul_m(rdata::MINUS_ONE.get())));
                for (i, f) in r.into_iter().enumerate() {
                    wr::<f32>(front.ptr(), 4 * i as isize, f);
                }
                ensure_matrix(e.ptr());
                copy3(self.up().ptr(), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x10));
                add_scaled(source.ptr(), front, rdata::QUARTER.get());
            } else {
                add_scaled(source.ptr(), front, rdata::QUARTER.get());
                negate3(front.ptr());
            }
        }
        if ped {
            source.x().write(f32_of(x(self.horizontal_angle().read()).fcos().fchs()));
            source.y().write(f32_of(x(self.horizontal_angle().read()).fsin().fchs()));
            source.z().write(0.0);
            let e = tgt();
            let dd = x(rd::<f32>(e.ptr(), 0x580))
                .fmul_m(source.z().read())
                .fadd(x(rd::<f32>(e.ptr(), 0x57C)).fmul_m(source.y().read()))
                .fadd(x(rd::<f32>(e.ptr(), 0x578)).fmul_m(source.x().read()));
            source.z().write(f32_of(dd.fsubr_m(source.z().read()).fadd_m(rdata::THREE_TENTHS.get())));
            vector_normalise(source.ptr().cast::<[f32;3]>());
            let mut zz = x(TWO.get()).fadd_m(PED_ZOOM_SMOOTHED.get());
            if !jne(x(rdata::THREE_FIFTHS.get()), zz, 0x41) {
                zz = x(rdata::THREE_FIFTHS.get());
            }
            let zx = zz.fmul_m(source.x().read());
            let l38 = f32_of(zz.fmul_m(source.y().read()));
            let l3c = f32_of(zz.fmul_m(source.z().read()));
            source.x().write(f32_of(zx.fadd_m(p[0])));
            source.y().write(f32_of(x(l38).fadd_m(p[1])));
            source.z().write(f32_of(x(l3c).fadd_m(p[2])));
            let idx = (g::<i32>(PED_ZOOM).read() as u32).wrapping_mul(4).wrapping_sub(4);
            let tab = |base: u32| base.wrapping_add(idx) as usize;
            let l14 = g::<u32>(tab(0x8CCE40)).read();
            let l18 = g::<u32>(tab(0x8CCE34)).read();
            if !get_task_swim(rd::<GPtr<u8>>((tgt()).ptr(), 0x47C)).is_null() {
                let a = x(d(tab(0x8CCE28)));
                let bv = x(d(tab(0x8CCE1C)));
                let dx = x(p[0]).fsub_m(source.x().read());
                let dy = x(p[1]).fsub_m(source.y().read());
                let l48 = f32_of(x(p[2]).fsub_m(source.z().read()));
                let l34 = f32_of(dx.fmul(a));
                let dya = dy.fmul(a);
                let dza = x(l48).fmul(a);
                source.x().write(f32_of(x(l34).fadd_m(p[0])));
                source.y().write(f32_of(dya.fadd_m(p[1])));
                source.z().write(f32_of(dza.fadd_m(p[2])));
                source.z().write(f32_of(bv.fadd_m(source.z().read())));
            }
            source.z().write(f32_of(x(f32::from_bits(l14)).fadd_m(source.z().read())));
            p[2] = f32_of(x(p[2]).fadd_m(f32::from_bits(l18)));
            the_camera().handle_camera_motion_for_ducking(tgt().into(), source.into(), vp(&mut p), 0);
            let e = tgt();
            EXTRA_ENTITIES_COUNT.set(0);
            if !e.is_null() {
                let h = get_task_hold(rd::<GPtr<u8>>(e.ptr(), 0x47C), 0);
                if !h.is_null() {
                    let held = rd::<u32>(h, 8);
                    if held != 0 {
                        let n = EXTRA_ENTITIES_COUNT.get();
                        g::<u32>((EXTRA_ENTITIES as u32).wrapping_add(n.wrapping_mul(4)) as usize).write(held);
                        EXTRA_ENTITIES_COUNT.set(n.wrapping_add(1));
                    }
                }
            }
            g::<u8>(0x8A5B14).write(1);
            g::<u8>(0x8A5B15).write(1);
            CAM_COLLIDE_WITH_PEDS.ptr().cast::<u8>().write(1);
            Camera::camera_col_det_and_react(source.ptr(), vp(&mut p));
            sub3(front.into(), vp(&mut p), source.into());
            self.get_vectors_ready_for_rw();
            the_camera().improve_near_clip(GPtr::NULL, tgt().into(), source.into(), vp(&mut p));
            if g::<i32>(PED_ZOOM).read() == 1 {
                let cam = g::<GPtr<u8>>(SCENE_CAMERA).read();
                if !jne(x(rd::<f32>(cam, 0x80)), x(rdata::ONE_TWENTIETH.get()), 0x41) {
                    rw_camera_set_near_clip_plane(cam, rdata::ONE_TWENTIETH.get());
                }
            }
        }
        self.get_vectors_ready_for_rw();
        1
    }

    /// Thiscall, `ret 4`, AL; the mode test goes through the `.text` fragment 0x4012B0 that loads the
    /// target. Sets `m_bLookingLeft` (+8) or `m_bLookingRight` (+9) first, then:
    /// - car (modes 0x12 / 0x16 / 3, vehicle target): dist = `m_fCaMaxDistance` (0x12) or 9.0; in mode 0x16
    ///   the boat look height lifts the source (unless `Cam1stPersonForPlayer`); source.xy = pos.xy +
    ///   (cos|sin)(atan(fwd.xy) + dir * pi/2) * dist (dir = +-1); the collision passes; the source height
    ///   is limited to `max(min(oldZ, max(colTop, fudge.z) + 0.1), current)`; front = pos - source, front.z
    ///   + 1.1 (+ 1.2 more in mode 0x16), vectors for RW.
    /// - first person in a vehicle (mode 0x10): near clip [0x8CCE50]; boats with a driver take the driver's
    ///   bone 4 + right * (0.7 | 0.3) + up * 0.2 as the source, boats without one lower it by 0.5;
    ///   non-bikes move it back by right * 0.35; up = normalised up axis, front = normalised `fwd x up`
    ///   (`up x fwd` for left); appearance 2 moves the source back by front * 1.45.
    /// - ped: nothing more. Returns 1, or 0 when no case applies.
    #[hook(addr = 0x520E40, conv = thiscall, name = "CCam::LookRight", expect = "83 EC 34 53 55 56 8B F1", this = "CCam")]
    pub fn look_right(self, right: u32) -> u8 {
        let tgt = || self.cam_target_entity().get();
        let right = right as u8 != 0;
        let mode = self.mode().read();
        let car = (mode == 0x12 || mode == 0x16 || mode == 3) && rd::<u8>((tgt()).ptr(), 0x36) & 7 == 2;
        let e = tgt();
        let ty = rd::<u8>(e.ptr(), 0x36) & 7;
        let ped = ty == 3;
        let first = mode == 0x10 && ty == 2;
        let dir = if right {
            self.looking_right().write(true);
            k(K_ONE)
        } else {
            self.looking_left().write(true);
            k(K_M1)
        };
        let source = self.source();
        let front = self.front();
        if car {
            let pp = pos_of(e.ptr());
            let p: [f32; 3] = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)];
            let dist = if mode == 0x12 {
                self.ca_max_distance().read()
            } else {
                if mode == 0x16 {
                    let mut h: f32 = 0.0;
                    if self.get_boat_look_lr_behind_cam_height(GPtr::<f32>::from_raw(&mut h).cast::<u8>()) != 0
                        && cam_1st_person_for_player() == 0
                    {
                        source.z().write(f32_of(x(p[2]).fadd_m(h)));
                    }
                }
                k(0x4110_0000)
            };
            let e = tgt();
            ensure_matrix(e.ptr());
            let mut fw: [f32; 3] = [0.0; 3];
            copy3(vp(&mut fw), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x10));
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut fw)));
            let at = X87::from_f64_exact(get_atan_of_xy(f32::from_bits(fw[0].to_bits()), f32::from_bits(fw[1].to_bits())));
            let a = at.fadd(x(dir).fmul_m(k(K_HPI)));
            source.x().write(f32_of(a.fcos().fmul_m(dist).fadd_m(p[0])));
            source.y().write(f32_of(a.fsin().fmul_m(dist).fadd_m(p[1])));
            let cm = get_col_model((tgt()).ptr());
            let old_z = source.z().read();
            let mut c = p;
            IGNORE_ENTITY.set((tgt()).ptr());
            EXTRA_ENTITIES_COUNT.set(0);
            the_camera().camera_vehicle_mode_special_cases((tgt()).ptr());
            Camera::camera_col_det_and_react(source.ptr(), vp(&mut c));
            IGNORE_ENTITY.set(GPtr::NULL);
            let e = tgt();
            let pz = rd::<f32>(pos_of(e.ptr()), 8);
            let side = if right {
                ensure_matrix(e.ptr());
                x(rd::<f32>(rd::<GPtr<u8>>(e.ptr(), 0x14), 8)).fmul_m(ColModel::from(cm).bound_box().min().x().read())
            } else {
                ensure_matrix(e.ptr());
                x(ColModel::from(cm).bound_box().max().x().read()).fmul_m(rd::<f32>(rd::<GPtr<u8>>(e.ptr(), 0x14), 8))
            };
            let e = tgt();
            let l28 = f32_of(side.fadd_m(pz));
            ensure_matrix(e.ptr());
            let h = x(ColModel::from(cm).bound_box().max().z().read())
                .fmul_m(rd::<f32>(rd::<GPtr<u8>>(e.ptr(), 0x14), 0x28))
                .fadd_m(l28);
            let fudge_z = || x(self.target_coors_for_fudge_inter().z().read());
            let m = if jp(h, fudge_z(), 0x05) { h } else { fudge_z() };
            let mut v = if !jp(x(old_z), x(k(0x3DCC_CCCD)).fadd(m), 0x05) {
                x(old_z)
            } else {
                let mx = if jp(h, fudge_z(), 0x05) { h } else { fudge_z() };
                mx.fadd_m(k(0x3DCC_CCCD))
            };
            if jne(v, x(source.z().read()), 0x41) {
                v = x(source.z().read());
            }
            source.z().write(f32_of(v));
            sub3(front.into(), pos_of((tgt()).ptr()), source.into());
            let fz = x(front.z().read()).fadd_m(k(0x3F8C_CCCD));
            front.z().write(f32_of(fz));
            if mode == 0x16 {
                front.z().write(f32_of(fz.fadd_m(k(0x3F99_999A))));
            }
            self.get_vectors_ready_for_rw();
            return 1;
        }
        if first {
            if right {
                self.looking_right().write(true);
            } else {
                self.looking_left().write(true);
            }
            rw_camera_set_near_clip_plane(g::<GPtr<u8>>(SCENE_CAMERA).read(), ONE_TWENTIETH_8CCE50.get());
            let e = tgt();
            if rd::<i32>(e.ptr(), 0x590) == 5 {
                let drv = rd::<GPtr<u8>>(e.ptr(), 0x460);
                if !drv.is_null() {
                    let mut bp: [f32; 3] = [0.0; 3];
                    ped_set_ped_position_in_car(drv);
                    update_rw_matrix(drv);
                    update_rw_frame(drv.into());
                    update_rp_hanim(drv);
                    ped_get_bone_position(drv, vp(&mut bp), 4, 1);
                    let m = get_matrix((tgt()).ptr());
                    let s = if right {
                        UNKNOWN_8CC498.get()
                    } else {
                        UNKNOWN_8CC49C.get()
                    };
                    let mut tmp: [f32; 3] = [0.0; 3];
                    let r = vec_s_mul(vp(&mut tmp), f32::from_bits(s), m);
                    vector_add_assign(vp(&mut bp), r);
                    let m2 = get_matrix((tgt()).ptr());
                    let ux = x(ONE_FIFTH.get()).fmul_m(Matrix::from(m2).up().x().read());
                    let uy = x(ONE_FIFTH.get()).fmul_m(Matrix::from(m2).up().y().read());
                    let l40 = f32_of(x(ONE_FIFTH.get()).fmul_m(Matrix::from(m2).up().z().read()));
                    bp[0] = f32_of(ux.fadd_m(bp[0]));
                    source.x().write(bp[0]);
                    bp[1] = f32_of(uy.fadd_m(bp[1]));
                    source.y().write(bp[1]);
                    bp[2] = f32_of(x(l40).fadd_m(bp[2]));
                    source.z().write(bp[2]);
                } else {
                    source.z().write(f32_of(x(source.z().read()).fsub_m(k(K_HALF))));
                }
            }
            let e = tgt();
            if rd::<i32>(e.ptr(), 0x590) != 9 {
                ensure_matrix(e.ptr());
                sub_scaled(source.ptr(), Vector::from(rd::<GPtr<u8>>(e.ptr(), 0x14)), k(0x3EB3_3333));
            }
            let up = self.up();
            let e = tgt();
            ensure_matrix(e.ptr());
            copy3(up.ptr(), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x20));
            vector_normalise(up.ptr().cast::<[f32;3]>());
            let e = tgt();
            ensure_matrix(e.ptr());
            copy3(front.ptr(), rd::<GPtr<u8>>(e.ptr(), 0x14).byte_add(0x10));
            vector_normalise(front.ptr().cast::<[f32;3]>());
            let mut tmp: [f32; 3] = [0.0; 3];
            let r = if right {
                cross_product(vp(&mut tmp), front.into(), up.into())
            } else {
                cross_product(vp(&mut tmp), up.into(), front.into())
            };
            copy3(front.ptr(), r);
            vector_normalise(front.ptr().cast::<[f32;3]>());
            if get_vehicle_appearance((tgt()).ptr()) as i32 == 2 {
                sub_scaled(source.ptr(), front, k(0x3FB9_999A));
            }
            return 1;
        }
        u8::from(ped)
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_CAM_PROCESS_FOLLOW_CAR_SA,
    HOOK_CAM_ROT_CAM_IF_IN_FRONT_CAR,
    HOOK_CAM_LOOK_BEHIND,
    HOOK_CAM_LOOK_RIGHT,
];
