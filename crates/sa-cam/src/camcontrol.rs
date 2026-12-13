//! PORT-CAM-3: `CCamera::CamControl` (0x527FA0), the per-frame choice of the camera mode (3912
//! instructions). Ported from the 1.0 US bytes; `docs/re/specs/CAM/CCamera.md` (0x527FA0) as the reading
//! aid (gta-reversed has no body: `plugin::CallMethod`). Stack slots are named as in the spec: `Lxx` =
//! `[esp+0xXX]` of the final frame, i.e. entry ESP - 0xC4 + 0xXX.
//!
//! Every value the original copies with integer moves is carried as raw dwords; float arithmetic goes
//! through `sa_math::x87` in the original's operand order, with the f32 stores where the bytes store.
//! Results of callees returned in ST0 (`GetATanOfXY`, `GetHeading`, `CVector::Magnitude`) come through an
//! f64 (the documented approximation of the earlier CAM passes).

use sa_core::mem::Global;
use sa_core::abi::{Fp, HookReg, entry_residue, stack_footprint};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_world::world::common::{find_player_ped, find_player_vehicle};
use sa_world::world::cworld::{PLAYER_IN_FOCUS, PLAYER_INFO_SIZE, PLAYERS};

use crate::camctl::{clean_up_old_reference, register_reference};
use crate::common::{g, k, rd, wr, x, xi};
pub use crate::bindings::pad_540e80;
pub use sa_input::bindings::get_pad as cc_get_pad;
pub use sa_core::bindings::tm_get_task_secondary as cc_task_secondary;
pub use sa_core::bindings::vector_magnitude as cc_magnitude;
pub use sa_core::bindings::vector_normalise as cc_normalise;
pub use sa_pop::bindings::cam_stairs_for_player;
pub use sa_world::bindings::cam_get_weapon_first_person_on as cc_weapon_first_person_on;
pub use sa_world::bindings::camera_set_cam_position_for_fixed_mode as cc_set_fixed;
pub use sa_world::bindings::find_doors_with_garage;
pub use sa_world::bindings::get_task_jet_pack as cc_task_jet_pack;
pub use sa_world::bindings::get_vehicle_appearance as cc_vehicle_appearance;
pub use sa_world::bindings::is_coop_game_going_on as cc_is_coop;
pub use sa_world::bindings::pad_get_enter_targeting as cc_pad_enter_targeting;
pub use sa_world::bindings::pad_get_ped_walk_left_right as cc_pad_walk_lr;
pub use sa_world::bindings::pad_get_ped_walk_up_down as cc_pad_walk_ud;
pub use sa_world::bindings::pad_get_target;
pub use sa_world::bindings::ped_is_ped_in_control as cc_is_ped_in_control;
pub use sa_world::bindings::placeable_get_heading as cc_get_heading;
pub use sa_world::bindings::placeable_get_matrix as cc_get_matrix;
pub use sa_world::bindings::process_line_of_sight as cc_process_los;
pub use sa_world::bindings::tm_find_active_task_by_type as cc_find_active_task_by_type;
pub use sa_world::bindings::vector_add as cc_vec_add;
pub use sa_world::bindings::vector_sub as cc_vec_sub;
pub use sa_core::bindings::world_get_is_line_of_sight_clear as cc_los;
pub use crate::bindings::pad_540f80;
pub use sa_core::bindings::audio_report_frontend_event as cc_report_frontend_audio;
pub use sa_core::bindings::get_atan_of_xy as cc_atan_xy;
pub use sa_pop::bindings::cull_zones_find_zone_with_stairs_for_player as find_zone_with_stairs_for_player;
pub use sa_world::bindings::find_ground_z_for_3d_coord as cc_find_ground_z;
pub use sa_world::bindings::intel_get_task_hold as cc_task_hold;
pub use sa_world::bindings::vector_mul_scalar as cc_vec_mul_s;
pub use sa_world::bindings::vector_scale as cc_vec_s_mul;
use sa_world::views::Garage;
use sa_core::rdata::ONE_FIFTH;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::PI_OVER_180;
use sa_core::shared_globals::REPLAY_MODE;
use sa_core::timer::CODE_PAUSE;
use sa_core::timer::USER_PAUSE;
use sa_core::rdata::FOUR;
use sa_core::rdata::SEVEN_TENTHS;
use sa_core::rdata::TWO_POINT_1;
use crate::globals::G_PLAYER_PED_VISIBLE;
use sa_pop::globals::SPEED_FX_USER_FRAME;
use crate::camera::DID_WE_PROCESS_ANY_CINEMA_CAM;
use sa_pop::globals::MODEL_VIEWER;
orig! {
    /// `CPad` 0x5404A0 (cycle-camera "just down", AL)
    pub fn pad_cycle_camera_down(pad: GPtr<u8>) -> u8 = thiscall 0x5404A0 => unported;
    /// `CPad::sub_5404F0` (AL)
    pub fn pad_5404f0(pad: GPtr<u8>) -> u8 = thiscall 0x5404F0 => unported;
    /// `CPad::sub_540530` (AL)
    pub fn pad_540530(pad: GPtr<u8>) -> u8 = thiscall 0x540530 => unported;
    /// `CCullZones::CamCloseInForPlayer()` (0x72DD20, AL)
    pub fn cam_close_in_for_player() -> u8 = cdecl 0x72DD20 => unported;
    /// the cull zone's centre (0x72D6D0, thiscall, `ret 4`, returns `out`)
    pub fn zone_centre(zone: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall 0x72D6D0 => crate::camproc::cull_zone_centre;
    /// `CGarages::IsPointInAGarageCameraZone(CVector)` (0x449BA0, the vector by value; AL)
    pub fn is_point_in_garage_camera_zone(px: u32, py: u32, pz: u32) -> u8 = cdecl 0x449BA0 => unported;
    /// `CGarages::CameraShouldBeOutside()` (0x448650, AL)
    pub fn camera_should_be_outside() -> u8 = cdecl 0x448650 => unported;
    /// `CPed::CanWeRunAndFireWithWeapon()` (0x5E88E0, AL)
    pub fn cc_can_run_and_fire(ped: GPtr<u8>) -> u8 = thiscall 0x5E88E0 => unported;
}
const AUDIO_ENGINE: usize = 0xB6BC90;
const PLAYER1_PED: usize = 0xB7CF28;

/// `.data` / `.rdata` constants (bits).
const K_012: u32 = 0x3DF5_C28F; // 0.12 [0x85A6F0]
const K_ZERO: u32 = 0; // [0x858B50]
const K_HALF: u32 = 0x3F00_0000; // 0.5 [0x858B8C]
const K_ONE: u32 = 0x3F80_0000; // 1.0 [0x858624]
const K_2P32: u32 = 0x4F80_0000; // 2^32 [0x858C54]
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
use sa_core::field::gf as kd;

use sa_world::world::common::entity_pos as pos;

use sa_world::world::common::entity_type as etype;

/// `m_aCams[m_nActiveCam]` (index re-read at every use).
fn cam(this: GPtr<u8>) -> Cam {
    crate::common::active_cam(Camera::from(this))
}

/// `m_aCams[(m_nActiveCam + 1) signed-mod 2]`
fn other_cam(this: GPtr<u8>) -> Cam {
    let camera = Camera::from(this);
    crate::common::cam_of(camera, (i32::from(camera.active_cam().read()) + 1) % 2)
}

fn cam_mode(this: GPtr<u8>) -> u16 {
    cam(this).mode().read()
}

fn req() -> u16 {
    REQ.get()
}

fn set_req(v: u16) {
    REQ.set(v)
}

fn pad() -> GPtr<u8> {
    cc_get_pad(0)
}

fn ped0() -> GPtr<u8> {
    find_player_ped(-1)
}

/// `CWorld::Players[CWorld::PlayerInFocus].m_pPed`
fn focus_ped() -> GPtr<u8> {
    let focus = usize::from(PLAYER_IN_FOCUS.get());
    g::<GPtr<u8>>(PLAYERS + focus * PLAYER_INFO_SIZE).read()
}

fn tgt(this: GPtr<u8>) -> GPtr<u8> {
    let camera = Camera::from(this);
    GPtr::<u8>::from(camera.target_entity().read())
}

use sa_core::field::ptr_of as vbuf;

use sa_core::field::copy3;

use sa_math::fpu::fcom_parity as tjp;

use sa_math::fpu::fcom_any as tjne;

use sa_math::fpu::fcom_jnp as tjnp;
use sa_math::fpu::st0;

/// `(float)(uint32)v`: `fild dword` plus 2^32 when the sign bit is set.
fn fild_u32(v: u32) -> X87 {
    let f = xi(v as i32);
    if (v as i32) < 0 { f.fadd_m(k(K_2P32)) } else { f }
}

/// The zoom smoothing toward `v` (2e / 3c, script and base cases): `s < v`: `n = step + s`, `n > v`
/// gives `v`; else `n = s - step`, `n < v` gives `v` (NaN keeps `n`). `vr` re-reads the target.
fn smooth_toward(s_p: GPtr<u8>, vr: impl Fn() -> f32) {
    let s = x(rd::<f32>(s_p, 0));
    let lt = !tjp(s, x(vr()), 0x05);
    let step = x(TIME_STEP.get()).fmul_m(k(K_012));
    let r = if lt {
        let n = step.fadd_m(rd::<f32>(s_p, 0));
        if tjne(n, x(vr()), 0x41) { n } else { x(vr()) }
    } else {
        let n = step.fsubr_m(rd::<f32>(s_p, 0));
        if tjp(n, x(vr()), 0x05) { n } else { x(vr()) }
    };
    wr::<f32>(s_p, 0, r.to_f32());
}

/// The smoothing toward a fixed bound `b` (the cull-zone case, the bound loaded before the compare):
/// `s < b`: `n = step + s`, `b >= n` (or NaN) keeps `n`; else `n = s - step`, `b <= n` (or NaN) keeps it.
fn smooth_toward_const(s_p: GPtr<u8>, b: f32) {
    let s = x(rd::<f32>(s_p, 0));
    let lt = !tjp(s, x(b), 0x05);
    let step = x(TIME_STEP.get()).fmul_m(k(K_012));
    let r = if lt {
        let n = step.fadd_m(rd::<f32>(s_p, 0));
        if tjp(x(b), n, 0x05) { n } else { x(b) }
    } else {
        let n = step.fsubr_m(rd::<f32>(s_p, 0));
        if tjne(x(b), n, 0x41) { n } else { x(b) }
    };
    wr::<f32>(s_p, 0, r.to_f32());
}

/// `test ah, 0x44; jp` not taken: equal (also -0 vs 0), not NaN.
fn eq0(v: f32) -> bool {
    !tjp(x(v), x(k(K_ZERO)), 0x44)
}

/// The stairs zone's extent `n` (2d / 3d): with the zone's int16 words a = +4, b = +6, c = +8,
/// d = +0xA: `|a| + |c| > |b| + |d| ? |a| + |c| : |b| + |d|` (re-reading the words as the bytes).
fn zone_extent(z: GPtr<u8>) -> i32 {
    let w = |o: isize| i32::from(rd::<i16>(z, o));
    let ac = w(4).abs() + w(8).abs();
    let bd = w(6).abs() + w(0xA).abs();
    if ac > bd {
        w(4).abs() + w(8).abs()
    } else {
        w(6).abs() + w(0xA).abs()
    }
}

/// LOS9(a, b) = `GetIsLineOfSightClear(a, b, true, false, false, false, false, false, true)`.
fn los9(a: GPtr<u8>, b: GPtr<u8>) -> bool {
    cc_los(a, b, 1, 0, 0, 0, 0, 0, 1) != 0
}

/// The stairs push-out (2d / 3d): `k = (float)n + (float)n`; `W = pos(T) + k*dir`; LOS9(pos(T), W) ->
/// `out = W`; else `W = pos(T) - k*dir`, LOS9 -> `out = W`. `tmp64` is L64, `tmpw` the W slot.
fn stairs_push_out(
    this: GPtr<u8>,
    zone: GPtr<u8>,
    dir: GPtr<u8>,
    out: GPtr<u8>,
    tmp64: GPtr<u8>,
    w: GPtr<u8>,
) {
    let n = zone_extent(zone);
    let kk = xi(n).fadd(xi(n)).to_f32().to_bits();
    let t = tgt(this);
    cc_vec_s_mul(tmp64, f32::from_bits(kk), dir);
    cc_vec_add(w, pos(t), tmp64);
    if los9(pos(t), w) {
        copy3(out, w);
        return;
    }
    let t = tgt(this);
    let p = pos(t);
    cc_vec_s_mul(tmp64, f32::from_bits(kk), dir);
    let mut l88 = [0u32; 3];
    cc_vec_sub(vbuf(&mut l88), p, tmp64);
    copy3(w, vbuf(&mut l88));
    if los9(pos(t), w) {
        copy3(out, w);
    }
}

/// The door-based base point (2d / 3d doors): both doors `a + (b - a)*0.5f` (x: product stored f32
/// then `+ a.x`; y in the register; z: difference stored f32, then `*0.5 + a.z`).
fn door_mid(a: [u32; 3], b: [u32; 3]) -> [u32; 3] {
    let f = f32::from_bits;
    let dx = x(f(b[0])).fsub_m(f(a[0]));
    let dy = x(f(b[1])).fsub_m(f(a[1]));
    let dz = x(f(b[2])).fsub_m(f(a[2])).to_f32();
    let hx = dx.fmul_m(k(K_HALF)).to_f32();
    let hy = dy.fmul_m(k(K_HALF));
    let hz = x(dz).fmul_m(k(K_HALF));
    let rx = x(hx).fadd_m(f(a[0])).to_f32();
    let ry = hy.fadd_m(f(a[1])).to_f32();
    let rz = hz.fadd_m(f(a[2])).to_f32();
    [rx.to_bits(), ry.to_bits(), rz.to_bits()]
}

use sa_core::field::rd3u as read3;
use crate::views::{Cam, Camera};
use sa_core::views::Vector;
use sa_world::views::Vehicle;
use sa_core::view::View;
use crate::data::{ARREST_LATCH, ARREST_MODE_B70134, BYTE_B6EC34, FORCED_CAR_MODE, FOUR_8CCF04, HALF_8CCF14, MINUS_ZERO_POINT_SIX_FIVE, PED_ZOOM_SMOOTHED, PREV_PED_STATE, REQ, SEVENTEEN_POINT_FIVE, SYPHON_LATCH, THIRTY, THREE_POINT_ONE, THREE_POINT_SEVEN_FIVE, TWO_THOUSAND_EIGHT_HUNDRED_FIFTY, UNKNOWN_8CCF08};
use sa_core::rdata::ONE_AND_THREE_TWENTIETHS;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_core::timer::{TIME_MS, TIME_STEP};

/// The fixed camera from the garage doors (2d 0x528800 / 3d 0x52990C): `first` / `second` door
/// objects; `l88` = pos(T) as captured; `l50` the base used for the no-door direction; `back` the
/// `.data` back-off, `up` the `.data` height. `right` starts as given (L24 / L14).
#[allow(clippy::too_many_arguments)]
fn doors_fixed_cam(
    this: GPtr<u8>,
    first: GPtr<u8>,
    second: GPtr<u8>,
    l88: [u32; 3],
    l50: [u32; 3],
    back: usize,
    up: usize,
) {
    let camera = Camera::from(this);
    let mut a = [0u32; 3];
    let mut b = [0u32; 3];
    let mut right = [0u32; 3];
    if !first.is_null() {
        let d = rd::<GPtr<u8>>(first, 0x170);
        a = read3(pos(d));
        right = read3(cc_get_matrix(d));
    }
    if !second.is_null() {
        let d = rd::<GPtr<u8>>(second, 0x170);
        b = read3(pos(d));
        right = read3(cc_get_matrix(d));
    }
    let base = if !first.is_null() {
        if !second.is_null() { door_mid(a, b) } else { a }
    } else if !second.is_null() {
        b
    } else {
        let f = f32::from_bits;
        right[0] = x(f(l88[0])).fsub_m(f(l50[0])).to_f32().to_bits();
        right[1] = x(f(l88[1])).fsub_m(f(l50[1])).to_f32().to_bits();
        right[2] = 0;
        cc_normalise(GPtr::<u8>::cast::<[f32;3]>(vbuf(&mut right)));
        l88
    };
    let mut base = base;
    let mut off = [0u32; 3];
    let mut c = [0u32; 3];
    cc_vec_mul_s(vbuf(&mut off), vbuf(&mut right), f32::from_bits(g::<u32>(back).read()));
    cc_vec_add(vbuf(&mut c), vbuf(&mut base), vbuf(&mut off));
    c[2] = x(f32::from_bits(c[2])).fadd_m(kd(up)).to_f32().to_bits();
    let mut zero = [0u32; 3];
    cc_set_fixed(this, vbuf(&mut c), vbuf(&mut zero));
    camera.garage_fixed_cam_position_set().write_raw(1);
}

/// The jump-cut field copies shared by 4e, 6j and 7 (fixed-mode vector, target reference, fixed
/// source, up offset, last-above-water position from the other cam).
fn jump_cut_copies(this: GPtr<u8>, looking_at_vector: Option<u8>) {
    copy3(cam(this).ptr().byte_add(0x154), this.byte_add(0x860));
    let slot = cam(this).ptr().byte_add(0x21C);
    let old = rd::<GPtr<u8>>(slot, 0);
    if !old.is_null() {
        clean_up_old_reference(old.into(), slot.cast::<u8>());
    }
    cam(this).cam_target_entity().set(tgt(this).into());
    let slot = cam(this).ptr().byte_add(0x21C);
    register_reference(rd::<GPtr<u8>>(slot, 0).into(), slot);
    copy3(cam(this).ptr().byte_add(0x160), this.byte_add(0x86C));
    copy3(cam(this).ptr().byte_add(0x16C), this.byte_add(0x878));
    cam(this).cam_looking_at_vector().write_raw(looking_at_vector.unwrap_or(0));
    let dst = cam(this).ptr().byte_add(0x178);
    copy3(dst, other_cam(this).ptr().byte_add(0x178));
}

/// The heading test of 6b / 6f: `a` (already `- pi/2`) wrapped against `h = cam.m_fHorizontalAngle`
/// (+0xBC), then `30deg [.data 0x8CC46C] * 0.017453292 < |a - h|`.
fn heading_off(a: X87, h_cam: GPtr<u8>) -> bool {
    let h = || rd::<f32>(h_cam, 0xBC);
    let hp = x(h()).fadd_m(K_PI.get());
    let a = if !tjne(a, hp, 0x41) {
        a.fsub_m(K_2PI.get())
    } else {
        let hm = x(h()).fsub_m(K_PI.get());
        if tjp(a, hm, 0x05) { a } else { a.fadd_m(K_2PI.get()) }
    };
    let d = a.fsub_m(h()).fabs();
    let thr = x(THIRTY.get()).fmul_m(PI_OVER_180.get());
    tjnp(thr, d, 0x05)
}

#[hook]
impl Camera {
    /// See the module docs and the spec's blocks 1-8.
    ///
    /// Stack (`footprint`, ADR-001 §5b): on the vehicle stairs path without a garage the door pointers L74
    /// / L78 ([S-0x50] / [S-0x4C], S = entry ESP) are read without being written in this function (spec
    /// open question 1): the port reads the caller's residue there (`entry_residue`), as the original does.
    /// Footprint: the pushed EBX / EBP / ESI / EDI ([S-0xB8] .. [S-0xC4]) and the initial mode L90
    /// ([S-0x34]). Not reproduced: the other locals and the callees' frames (the window keeps the pre-call
    /// bytes).
    #[hook(
        addr = 0x527FA0,
        conv = thiscall,
        name = "CCamera::CamControl",
        expect = "81 EC B4 00 00 00 53 55 56",
        this = "CCamera",
        footprint = 0x1000
    )]
    pub fn cam_control(self) {
        let l90 = i32::from(cam_mode(self.ptr()) as i16);
        stack_footprint(&[
            (-0xB8, Fp::Ebx),
            (-0xBC, Fp::Ebp),
            (-0xC0, Fp::Esi),
            (-0xC4, Fp::Edi),
            (-0x34, Fp::Val(l90 as u32)),
        ]);
        cam_control_in(self, l90);
    }
}

/// [`cam_control`] without the stack bookkeeping.
pub fn cam_control_in(this: Camera, l90: i32) {
    // 1. prologue
    for o in [0x2E, 0x2F, 0x37, 0x36, 0x28, 0x35, 0x22, 0x20] {
        wr::<u8>(this.ptr(), o, 0);
    }
    let mut l10 = false; // switch now
    let mut l11 = false; // on stairs
    BYTE_B6EC34.set(0);
    if cam(this.ptr()).cam_target_entity().get().is_null() && tgt(this.ptr()).is_null() {
        let slot = this.target_entity().ptr();
        this.target_entity().set(focus_ped().into());
        register_reference(rd::<GPtr<u8>>(slot, 0).into(), slot);
    }
    let n = (this.zone_cull_frame_num_were_at().read() as i32).wrapping_add(1);
    let lim = this.check_cull_zone_this_num_frames().read() as i32;
    this.zone_cull_frame_num_were_at().write(n as u32);
    if n > lim {
        this.zone_cull_frame_num_were_at().write(1);
    }
    this.cull_zone_checks_on().write_raw(u8::from(this.zone_cull_frame_num_were_at().read() as i32 == lim));
    if this.cull_zone_checks_on().read_raw() == 1 {
        let r = cam_close_in_for_player();
        this.failed_cull_zone_test_previously().write_raw(u8::from(r != 0));
    }
    if this.looking_at_player().read_raw() == 1 {
        let p = pad();
        wr::<u8>(p, 0x10E, rd::<u8>(p, 0x10E) & 0xFE);
        let q = ped0();
        wr::<u32>(q, 0x1C, rd::<u32>(q, 0x1C) | 0x80);
    }
    let mut l12 = false;
    let mut di: u16;
    let paused =
        USER_PAUSE.ptr().cast::<u8>().read() != 0 || CODE_PAUSE.ptr().cast::<u8>().read() != 0 || this.idle_on().read();
    'common: {
        if paused {
            di = req();
            break 'common;
        }
        let mut l20: u32 = 0;
        let mut l3c: u32 = 0;
        if this.target_just_been_on_train().read_raw() == 1 {
            let t = tgt(this.ptr());
            if !(etype(t) == 2 && rd::<i32>(t, 0x590) == 6) {
                this.restore();
                let w = this.wide_screen_on().read_raw() == 1;
                this.target_just_came_off_train().write(true);
                this.target_just_been_on_train().write(false);
                this.wants_to_switch_widescreen_off().write_raw(u8::from(w));
            }
        }
        let t = tgt(this.ptr());
        let ty = etype(t);
        if ty == 2 {
            di = vehicle_target(this, &mut l11, &mut l20);
            break 'common;
        }
        if ty != 3 {
            di = req();
            break 'common;
        }
        match ped_target(this, &mut l11, &mut l3c, &mut l12) {
            Some(d) => di = d,
            None => di = req(),
        }
    }
    // 4b. co-op
    if this.cooperative_cam_mode().read() {
        let p0 = g::<GPtr<u8>>(PLAYERS).read();
        if !p0.is_null() {
            let p1 = g::<GPtr<u8>>(PLAYER1_PED).read();
            if !p1.is_null() {
                let in0 = rd::<u32>(p0, 0x46C) & 0x100 != 0;
                let v0 = rd::<GPtr<u8>>(p0, 0x58C);
                let ok = in0 && rd::<u32>(p1, 0x46C) & 0x100 != 0 && !v0.is_null() && {
                    let v1 = rd::<GPtr<u8>>(p1, 0x58C);
                    !v1.is_null()
                };
                if ok {
                    let v1 = rd::<GPtr<u8>>(p1, 0x58C);
                    this.target_entity().set(v0.into());
                    di = if v0 == v1 {
                        if this.allow_shooting_with2_players_in_car().read() {
                            this.mode_for_two_players_same_car_shooting_allowed().read()
                        } else {
                            this.mode_for_two_players_same_car_shooting_not_allowed().read()
                        }
                    } else {
                        this.mode_for_two_players_separate_cars().read()
                    };
                } else {
                    di = this.mode_for_two_players_not_both_in_car().read();
                }
                set_req(di);
            }
        }
    }
    // 4c. arrest latch
    let st = rd::<i32>(focus_ped(), 0x530);
    let mut l13 = false;
    if st == 0x3F {
        ARREST_LATCH.set(1);
    } else if ARREST_LATCH.get() != 0 {
        l13 = true;
        ARREST_LATCH.set(0);
    }
    let go = if PREV_PED_STATE.get() != 0x3F && st == 0x3F {
        !(this.car_zoom().read() as i32 == 0 && etype(tgt(this.ptr())) == 2)
    } else {
        false
    };
    PREV_PED_STATE.set(st);
    if go {
        di = 0x20;
        ARREST_MODE_B70134.set(0x20);
        cam(this.ptr()).reset_statics().write(true);
        set_req(di);
    } else if st == 0x3F {
        di = ARREST_MODE_B70134.ptr().cast::<u16>().read();
        set_req(di);
    }
    // 4d. dead player
    if rd::<i32>(focus_ped(), 0x530) == 0x37 {
        this.obbe_cinematic_car_cam_on().write(false);
        let cm = cam_mode(this.ptr());
        if cm == 0x1D {
            di = 0x1D;
        } else if cm == 0x20 {
            di = cm;
        } else {
            di = dead_player_mode(this.ptr());
        }
        set_req(di);
    }
    // 4e. restore by jump cut
    if this.restore_by_jump_cut().read_raw() == 1 {
        if ![4, 0x22, 7, 8, 0x33, 0x2E, 0xB, 0x1C, 0x23, 0x12, 3].contains(&di)
            && USE_MOUSE_3RD_PERSON.get() == 0
        {
            this.set_camera_directly_behind_for_follow_ped_cam_on_a_string();
        }
        let m = this.mode_to_go_to().read();
        cam(this.ptr()).mode().write(m);
        set_req(m);
        this.just_switched().write(true);
        cam(this.ptr()).reset_statics().write(true);
        jump_cut_copies(this.ptr(), None);
        this.restore_by_jump_cut().write(false);
        cam(this.ptr()).reset_statics().write(true);
        this.car_zoom_smoothed().write(this.car_zoom_base().read());
        this.ped_zoom_smoothed().write(this.ped_zoom_base().read());
        this.transition_state().write(false);
        this.doing_special_interp().write(false);
    }
    // 4f.
    if MODEL_VIEWER.get() != 0 {
        set_req(9);
    }
    // 5. cinema cameras
    l12 = true;
    let t = tgt(this.ptr());
    if !t.is_null() {
        if etype(t) == 2 {
            if (this.car_zoom().read() as i32) == 5 {
                this.obbe_cinematic_car_cam_on().write(true);
            }
        } else if (this.ped_zoom().read() as i32) == 5 {
            this.obbe_cinematic_ped_cam_on().write(true);
        }
    }
    if !find_player_vehicle(-1, 0).is_null() && rd::<i32>(find_player_vehicle(-1, 0), 0x590) == 6 {
        this.obbe_cinematic_car_cam_on().write(true);
    }
    let mut dx: u16 = 'dx: {
        let t = tgt(this.ptr());
        if !t.is_null() && etype(t) == 2 {
            let p = ped0();
            if !p.is_null() {
                let s = rd::<i32>(p, 0x530);
                if s == 0x3F || s == 0x37 {
                    this.obbe_cinematic_ped_cam_on().write(false);
                    let s = rd::<i32>(p, 0x530);
                    l12 = false;
                    if s == 0x3F {
                        set_req(0x20);
                        break 'dx 0x20;
                    }
                    if s == 0x37 {
                        set_req(0x1D);
                        break 'dx 0x1D;
                    }
                }
            }
        }
        req()
    };
    const NO_CINEMA: [u16; 20] = [
        0x1D, 0x17, 0x1C, 0xB, 7, 0x23, 8, 0x33, 0x20, 0x21, 0x22, 0x24, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x29,
        0x2D, 0x2E,
    ];
    if this.target_just_been_on_train().read_raw() == 1
        || NO_CINEMA.contains(&dx)
        || (this.who_is_in_control_of_the_camera().read() as i32) == 1
        || this.just_came_out_of_garage().read()
        || this.player_is_in_garage().read()
        || cam_mode(this.ptr()) == 0x1D
    {
        l12 = false;
    }
    if this.cinema_camera().read() {
        this.obbe_cinematic_car_cam_on().write(true);
        l12 = true;
    }
    if this.obbe_cinematic_ped_cam_on().read() && l12 {
        // straight to block 6
    } else if this.obbe_cinematic_car_cam_on().read() && l12 {
        SPEED_FX_USER_FRAME.set(0);
        let t = tgt(this.ptr());
        if etype(t) == 2 {
            let sub = rd::<i32>(t, 0x594);
            if sub == 4 {
                this.process_obbe_cinema_camera_plane();
            } else if cc_vehicle_appearance(t) as i32 == 3 {
                this.process_obbe_cinema_camera_heli();
            } else if sub == 5 {
                this.process_obbe_cinema_camera_boat();
            } else if sub == 6 {
                this.process_obbe_cinema_camera_train();
            } else {
                this.process_obbe_cinema_camera_car();
            }
            dx = req();
        }
    } else {
        if this.player_is_in_garage().read() && this.obbe_cinematic_car_cam_on().read() {
            l10 = true;
        }
        l12 = false;
        DID_WE_PROCESS_ANY_CINEMA_CAM.ptr().cast::<u8>().write(0);
    }
    // 6 / 7. mode decision
    if this.looking_at_player().read_raw() == 1 {
        looking_at_player(this, dx, l10, l11, l13);
    } else {
        not_looking_at_player(this, dx);
    }
    tail(this, l12, l90);
}

/// Block 2 (0x52812F-0x528D0C): vehicle target. Returns DI for the common part.
fn vehicle_target(this: Camera, l11: &mut bool, l20: &mut u32) -> u16 {
    let forced = FORCED_CAR_MODE.get();
    if forced > 0 {
        set_req(forced as u16);
        FORCED_CAR_MODE.set(-1);
    }
    if rd::<i32>(tgt(this.ptr()), 0x590) == 6 {
        set_req(3);
        return 3;
    }
    // b. zoom cycling
    'b: {
        if !(pad_cycle_camera_down(pad()) != 0 || pad_5404f0(pad()) != 0) {
            break 'b;
        }
        if REPLAY_MODE.get() == 1 || this.wide_screen_on().read() {
            break 'b;
        }
        if this.failed_cull_zone_test_previously().read() {
            break 'b;
        }
        if !(this.looking_at_player().read_raw() == 1 || (this.who_is_in_control_of_the_camera().read() as i32) == 2) {
            break 'b;
        }
        if cc_is_coop() != 0 {
            break 'b;
        }
        let down = pad_cycle_camera_down(pad()) != 0;
        let z = this.car_zoom().read() as i32 + if down { -1 } else { 1 };
        this.car_zoom().write(z as u32);
        if z > 5 {
            this.car_zoom().write(0);
        } else if z < 0 {
            this.car_zoom().write(5);
        }
        let z = this.car_zoom().read() as i32;
        if z == 4 {
            let v = if pad_cycle_camera_down(pad()) != 0 { 3 } else { 5 };
            this.car_zoom().write(v as u32);
        } else if z == 0 && this.disable_first_person_in_car().read() {
            let v = if pad_cycle_camera_down(pad()) != 0 { 5 } else { 1 };
            this.car_zoom().write(v as u32);
        }
    }
    // c.
    if this.failed_cull_zone_test_previously().read() {
        let z = this.car_zoom().read() as i32;
        if z != 4 && z != 0 {
            set_req(18);
        }
    }
    // d. boats, garages and stairs
    'd: {
        let t = Vehicle::from(tgt(this.ptr()));
        let mut vt = rd::<i32>(t.ptr(), 0x590);
        if vt == 5 {
            if t.model_index().read() != 0x1CC {
                set_req(0x16);
                break 'd;
            }
            vt = 0;
        } else if vt != 0 && vt != 9 {
            break 'd;
        }
        let mut stairs = GPtr::<u8>::from_addr(0);
        if vt == 9 && cam_stairs_for_player() != 0 {
            stairs = find_zone_with_stairs_for_player();
            if !stairs.is_null() {
                *l11 = true;
            }
        }
        let p = read3(pos(tgt(this.ptr())));
        if is_point_in_garage_camera_zone(p[0], p[1], p[2]) == 0 && !*l11 {
            if this.player_is_in_garage().read() {
                this.just_came_out_of_garage().write(true);
                this.player_is_in_garage().write(false);
            }
            this.garage_fixed_cam_position_set().write(false);
            set_req(18);
            break 'd;
        }
        'set: {
            if !((!this.garage_fixed_cam_position_set().read() && this.looking_at_player().read_raw() == 1) || (this.who_is_in_control_of_the_camera().read() as i32) == 2) {
                break 'set;
            }
            let gar: GPtr<u8> = this.to_garage_we_are_in().read().into();
            if gar.is_null() && stairs.is_null() {
                break 'set;
            }
            let t = Vehicle::from(tgt(this.ptr()));
            let pt = read3(pos(t.ptr())); // the pointer taken at 0x528363 (pos(T))
            let mut l30 = [0u32; 3];
            let mut l40 = [0u32; 3];
            let mut l50 = [0u32; 3];
            let mut doors = [0u32; 2]; // L74 / L78
            let sel: u32;
            if !gar.is_null() {
                let d = GPtr::from_raw(doors.as_mut_ptr()).cast::<u8>();
                find_doors_with_garage(gar, d, d.byte_add(4));
                let first = GPtr::<u8>::from_addr(doors[0] as usize);
                if !first.is_null() {
                    sel = 1;
                    let fp = pos(first);
                    l30[0] = rd::<u32>(fp, 0);
                    l30[1] = rd::<u32>(fp, 4);
                    l30[2] = 0;
                } else if doors[1] != 0 {
                    sel = 2;
                } else {
                    sel = 1;
                    let tp = pos(tgt(this.ptr()));
                    l30[0] = rd::<u32>(tp, 0);
                    l30[1] = rd::<u32>(tp, 4);
                    l40[2] = 0;
                }
            } else {
                // stairs, no garage (0x528445)
                l30 = read3(cam(this.ptr()).ptr().byte_add(0x19C));
                l50 = pt;
                sel = 1;
                let f = f32::from_bits;
                let ddx = x(f(l50[0])).fsub_m(f(l30[0]));
                let ddy = x(f(l50[1])).fsub_m(f(l30[1]));
                let dist = ddy.fmul(ddy).fadd(ddx.fmul(ddx)).fsqrt();
                if !tjne(dist, x(kd(0x858B48)), 0x41) {
                    let t = Vehicle::from(tgt(this.ptr()));
                    cc_vec_sub(vbuf(&mut l40), pos(t.ptr()), vbuf(&mut l50));
                    l40[2] = 0;
                    cc_normalise(GPtr::<u8>::cast::<[f32;3]>(vbuf(&mut l40)));
                    let mut l64 = [0u32; 3];
                    let mut l14 = [0u32; 3];
                    stairs_push_out(
                        this.ptr(),
                        stairs,
                        vbuf(&mut l40),
                        vbuf(&mut l30),
                        vbuf(&mut l64),
                        vbuf(&mut l14),
                    );
                }
                // the residue door pointers (never written on this path)
                doors[0] = entry_residue(-0x50).unwrap_or(0);
                doors[1] = entry_residue(-0x4C).unwrap_or(0);
            }
            // stub 0x401B3B: the garage centre or the target's position
            let gar = this.to_garage_we_are_in().read();
            if !gar.is_none() {
                let gx = x(rd::<f32>(GPtr::<u8>::from(gar), 0x2C))
                    .fadd_m(rd::<f32>(GPtr::<u8>::from(gar), 0x28))
                    .fmul_m(k(K_HALF))
                    .to_f32();
                let gy = x(rd::<f32>(GPtr::<u8>::from(gar), 0x34))
                    .fadd_m(rd::<f32>(GPtr::<u8>::from(gar), 0x30))
                    .fmul_m(k(K_HALF))
                    .to_f32();
                l50 = [gx.to_bits(), gy.to_bits(), 0];
            } else {
                l30[2] = 0;
                if stairs.is_null() {
                    let t = Vehicle::from(tgt(this.ptr()));
                    let a = pos(t.ptr());
                    let b = pos(t.ptr());
                    l50 = [rd::<u32>(b, 0), x(rd::<f32>(a, 4)).to_f32().to_bits(), 0];
                }
            }
            // D = (sel == 1 ? L30 : L40) - L50 is dead (normalised into L7C, never read)
            let mut found = [0u8; 4];
            let t = Vehicle::from(tgt(this.ptr()));
            let pt = read3(pos(t.ptr()));
            let _ = cc_find_ground_z(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2]), GPtr::from_raw(found.as_mut_ptr()), GPtr::NULL);
            let l88 = pt;
            let mut d = [0u32; 3];
            let src = if sel == 1 { l30 } else { l40 };
            let f = f32::from_bits;
            d[0] = x(f(src[0])).fsub_m(f(l50[0])).to_f32().to_bits();
            d[1] = x(f(src[1])).fsub_m(f(l50[1])).to_f32().to_bits();
            d[2] = 0;
            cc_normalise(GPtr::<u8>::cast::<[f32;3]>(vbuf(&mut d)));
            let first = GPtr::<u8>::from_addr(doors[0] as usize);
            let second = GPtr::<u8>::from_addr(doors[1] as usize);
            doors_fixed_cam(this.ptr(), first, second, l88, l50, 0x8CCF1C, 0x8CCF18);
        }
        // d-tail (0x528A6E)
        let stairs_set = !stairs.is_null();
        if (camera_should_be_outside() != 0 || *l11)
            && this.garage_fixed_cam_position_set().read_raw() == 1
            && (this.looking_at_player().read_raw() == 1 || (this.who_is_in_control_of_the_camera().read() as i32) == 2)
            && (!this.to_garage_we_are_in().read().is_none() || stairs_set)
        {
            set_req(15);
            this.player_is_in_garage().write(true);
        } else {
            if this.player_is_in_garage().read() {
                this.just_came_out_of_garage().write(true);
                this.player_is_in_garage().write(false);
            }
            set_req(18);
        }
    }
    // e. car zoom
    let mut l5c = [0u32; 1];
    let app = cc_vehicle_appearance(tgt(this.ptr())) as i32;
    this.get_arr_pos_for_vehicle_type(app, GPtr::<u8>::cast::<i32>(vbuf(&mut l5c)));
    let z = this.car_zoom().read() as i32;
    let di: u16;
    if z == 0 && !this.player_is_in_garage().read() {
        this.car_zoom_base().write(0.0);
        di = 16;
        set_req(di);
    } else {
        let tbl = match z {
            1 => Some(0x8CC3E0),
            2 => Some(0x8CC3F4),
            3 => Some(0x8CC408),
            _ => None,
        };
        if let Some(t) = tbl {
            this.car_zoom_base().write(f32::from_bits(g::<u32>(t + 4 * l5c[0] as usize).read()));
        }
        di = req();
    }
    if z == 4 && !this.player_is_in_garage().read() {
        this.car_zoom_base().write(f32::from_bits(K_ONE));
    }
    if eq0(this.car_zoom_total().read()) {
        this.car_zoom_total().write(this.car_zoom_base().read());
    }
    let s_p = this.car_zoom_smoothed().ptr();
    if this.use_script_zoom_value_car().read_raw() == 1 {
        smooth_toward(s_p, || this.car_zoom_value_script().read());
    } else if this.failed_cull_zone_test_previously().read() {
        *l20 = 0x3F26_6666;
        smooth_toward_const(s_p, MINUS_ZERO_POINT_SIX_FIVE.get());
    } else {
        smooth_toward(s_p, || this.car_zoom_base().read());
        if z == 3 && eq0(this.car_zoom_base().read()) {
            this.car_zoom_smoothed().write(this.car_zoom_base().read());
        }
    }
    let c = cam(this.ptr());
    Cam::well_buffer_me(f32::from_bits(*l20), GPtr::<u8>::cast::<f32>(c.close_in_car_height_offset().ptr()), GPtr::<u8>::cast::<f32>(c.close_in_car_height_offset_speed().ptr()), f32::from_bits(0x3DCC_CCCD), f32::from_bits(0x3E80_0000), 0);
    di
}

/// Block 3 (0x528D19-0x529FF4): ped target. `Some(di)` continues at 0x52A002 with that DI, `None` at
/// 0x529FFB (`di = (REQ.addr() as usize)`).
fn ped_target(this: Camera, l11: &mut bool, l3c: &mut u32, l12: &mut bool) -> Option<u16> {
    // a. zoom cycling
    'a: {
        if !(pad_cycle_camera_down(pad()) != 0 || pad_5404f0(pad()) != 0) {
            break 'a;
        }
        if REPLAY_MODE.get() == 1
            || this.wide_screen_on().read()
            || this.failed_cull_zone_test_previously().read()
            || this.first_person_being_used().read()
        {
            break 'a;
        }
        if !(this.looking_at_player().read_raw() == 1 || (this.who_is_in_control_of_the_camera().read() as i32) == 2) {
            break 'a;
        }
        if cc_is_coop() != 0 {
            break 'a;
        }
        let down = pad_cycle_camera_down(pad()) != 0;
        let z = this.ped_zoom().read() as i32 + if down { -1 } else { 1 };
        this.ped_zoom().write(z as u32);
        if z > 3 {
            this.ped_zoom().write(1);
        } else if z < 1 {
            this.ped_zoom().write(3);
        }
    }
    set_req(4);
    // b. first person
    let mut clear = true;
    let mut skip_clear = false;
    'b: {
        if !(this.looking_at_player().read_raw() == 1 || this.enable1rst_person_cam_cntrls_script().read()) {
            break 'b;
        }
        if etype(tgt(this.ptr())) != 3 {
            break 'b;
        }
        if this.wide_screen_on().read() && !this.enable1rst_person_cam_cntrls_script().read() {
            break 'b;
        }
        if this.cams().at(0).using_3rd_person_mouse_cam() != 0 {
            break 'b;
        }
        let intel = rd::<GPtr<u8>>(ped0(), 0x47C);
        if cc_task_secondary(intel.byte_add(4), 0).is_null() && pad_540e80(pad()) == 0 {
            pad_540f80(pad());
        }
        if !this.first_person_being_used().read() {
            skip_clear = true;
            clear = false;
            break 'b;
        }
        if cc_pad_walk_lr(pad()) != 0 || cc_pad_walk_ud(pad()) != 0 {
            break 'b;
        }
        if [0x1C, 0x1E, 0x20, 0x22, 0x1A]
            .iter()
            .any(|&o| rd::<i16>(pad(), o) != 0)
        {
            break 'b;
        }
        let dt = TIME_MS.get().wrapping_sub(this.first_person_cam_last_input_time().read());
        if !tjne(fild_u32(dt), x(TWO_THOUSAND_EIGHT_HUNDRED_FIFTY.get()), 0x41) {
            break 'b;
        }
        if cc_pad_enter_targeting(pad()) != 0 {
            this.just_jumped_out_of1st_person_because_of_target().write(true);
            break 'b;
        }
        skip_clear = true;
        clear = false;
    }
    if clear && !skip_clear {
        this.first_person_being_used().write(false);
    }
    let p = ped0();
    if cc_is_ped_in_control(p) == 0 || {
        let pd = rd::<GPtr<u8>>(ped0(), 0x480);
        !tjne(x(rd::<f32>(pd, 0x14)), x(k(K_ZERO)), 0x41)
    } {
        this.first_person_being_used().write(false);
    }
    if this.first_person_being_used().read() {
        set_req(0x10);
        let pp = pad();
        wr::<u8>(pp, 0x10E, rd::<u8>(pp, 0x10E) | 1);
    }
    // c. zoom smoothing
    let zoom = this.ped_zoom().read() as i32;
    let base_off = match zoom {
        1 => 0xDC,
        3 => 0xE4,
        _ => 0xE0,
    };
    let c = cam(this.ptr());
    this.ped_zoom_base().write(f32::from_bits(rd::<u32>(c.ptr(), base_off)));
    let s_p = this.ped_zoom_smoothed().ptr();
    if this.use_script_zoom_value_ped().read_raw() == 1 {
        smooth_toward(s_p, || this.ped_zoom_value_script().read());
    } else if this.failed_cull_zone_test_previously().read() {
        *l3c = 0x3F33_3333;
        smooth_toward_const(s_p, HALF_8CCF14.get());
    } else {
        smooth_toward(s_p, || this.ped_zoom_base().read());
        if zoom == 3 && eq0(this.ped_zoom_base().read()) {
            this.ped_zoom_smoothed().write(this.ped_zoom_base().read());
        }
    }
    Cam::well_buffer_me(f32::from_bits(*l3c), GPtr::<u8>::cast::<f32>(c.close_in_ped_height_offset().ptr()), GPtr::<u8>::cast::<f32>(c.close_in_ped_height_offset_speed().ptr()), f32::from_bits(0x3DCC_CCCD), f32::from_bits(0x3CCC_CCCD), 0);
    // d. garage / stairs
    let mut stairs = GPtr::<u8>::from_addr(0);
    if cam_stairs_for_player() != 0 {
        stairs = find_zone_with_stairs_for_player();
        if !stairs.is_null() {
            *l11 = true;
        }
    }
    let p = read3(pos(tgt(this.ptr())));
    let skip_to_e = if is_point_in_garage_camera_zone(p[0], p[1], p[2]) == 0 && !*l11 {
        if this.player_is_in_garage().read() {
            this.just_came_out_of_garage().write(true);
            this.player_is_in_garage().write(false);
        }
        this.garage_fixed_cam_position_set().write(false);
        true
    } else {
        false
    };
    if !skip_to_e {
        if !this.garage_fixed_cam_position_set().read() && this.looking_at_player().read_raw() == 1 {
            let gar = this.to_garage_we_are_in().read();
            if !gar.is_none() || *l11 {
                ped_fixed_from_stairs_or_garage(this, stairs, *l11);
            }
            ped_doors(this.ptr());
        }
        // d-tail (0x529B9E)
        if (camera_should_be_outside() != 0 || *l11)
            && this.looking_at_player().read_raw() == 1
            && this.garage_fixed_cam_position_set().read_raw() == 1
            && (!this.to_garage_we_are_in().read().is_none() || *l11)
        {
            set_req(15);
            this.player_is_in_garage().write(true);
        } else {
            if this.player_is_in_garage().read() {
                this.just_came_out_of_garage().write(true);
                this.player_is_in_garage().write(false);
            }
            set_req(4);
        }
    }
    // e. weapon modes (0x529BF4)
    let wm = this.player_weapon_mode().mode().read();
    if pad_get_target(pad()) == 0
        && wm != 0
        && wm != 0x2D
        && wm != 0x37
        && wm != 0x41
        && !(wm == 0x2E && !rd::<GPtr<u8>>(ped0(), 0xFC).is_null())
    {
        this.clear_player_weapon_mode();
    }
    let mut di = this.player_mode().mode().read();
    if di != 0 {
        set_req(di);
    } else {
        di = req();
    }
    let bp = this.player_weapon_mode().mode().read();
    if bp == 0 || *l11 {
        return Some(di);
    }
    if [7, 8, 0x33, 0x22, 0x2D, 0x2E].contains(&bp) || cc_weapon_first_person_on(cam(this.ptr()).into()) != 0 {
        // f. first-person weapon (0x52A086)
        let d = if rd::<i32>(focus_ped(), 0x530) == 0x18
            && di != 0x25
            && cc_weapon_first_person_on(cam(this.ptr()).into()) == 0
        {
            4
        } else {
            bp
        };
        set_req(d);
        return Some(d);
    }
    if di == 0x25 {
        return Some(di);
    }
    *l12 = false;
    let c = cam(this.ptr());
    let mut l24 = read3(pos(tgt(this.ptr())));
    let mut l14 = [0u32; 3];
    let mut l40 = [0u32; 3];
    cc_vec_sub(vbuf(&mut l14), this.aiming_target_coors().ptr(), vbuf(&mut l24));
    cc_vec_sub(vbuf(&mut l40), c.source().ptr(), vbuf(&mut l24));
    let mut l20: u32 = 0;
    if rd::<GPtr<u8>>(ped0(), 0x71C).is_null() && rd::<u8>(rd::<GPtr<u8>>(ped0(), 0x480), 0x34) & 8 == 0 {
        return None;
    }
    if !rd::<GPtr<u8>>(ped0(), 0x71C).is_null() && etype(rd::<GPtr<u8>>(ped0(), 0x71C)) == 3 && {
        rd::<i32>(rd::<GPtr<u8>>(ped0(), 0x71C), 0x530) == 0x37
            || rd::<i32>(rd::<GPtr<u8>>(ped0(), 0x71C), 0x530) == 0x36
    } {
        *l12 = true;
        l20 = UNKNOWN_8CCF08.get();
    }
    let f = f32::from_bits;
    let l78 = x(f(l14[1]))
        .fmul_m(f(l14[1]))
        .fadd(x(f(l14[0])).fmul_m(f(l14[0])))
        .fsqrt()
        .to_f32();
    let l3c_angle = cc_atan_xy(f32::from_bits(l40[0]), f32::from_bits(l40[1])) as f32;
    let _ = cc_atan_xy(f32::from_bits(l14[0]), f32::from_bits(l14[1]));
    let mut di = this.player_weapon_mode().mode().read();
    set_req(di);
    let mut l74: u32 = 0;
    if di == 0x35 {
        if !*l12 {
            SYPHON_LATCH.set(0);
            return Some(di);
        }
        'aim: {
            if rd::<GPtr<u8>>(ped0(), 0x71C).is_null() {
                di = req();
                break 'aim;
            }
            if this.transition_state().read() && cam_mode(this.ptr()) != 0x23 {
                di = req();
                break 'aim;
            }
            di = 0x23;
            let thr = if cam_mode(this.ptr()) == 0x23 && etype(rd::<GPtr<u8>>(ped0(), 0x71C)) == 3 {
                FOUR_8CCF04.get()
            } else {
                f(l20)
            };
            if tjp(x(l78), x(thr), 0x05) {
                di = req();
                break 'aim;
            }
            l74 = 0x40B3_3333;
            set_req(di);
        }
    }
    if di != 0x23 {
        SYPHON_LATCH.set(0);
        return Some(di);
    }
    // 0x529EFA
    if SYPHON_LATCH.get() != 0 {
        return Some(di);
    }
    let t = tgt(this.ptr());
    let mut l20e = [0u32; 1];
    let pt = read3(pos(t));
    let a = x(l3c_angle);
    let cx = a.fcos().fmul_m(f(l74)).fadd_m(f(pt[0])).to_f32();
    let cy = a.fsin().fmul_m(f(l74)).fadd_m(f(pt[1])).to_f32();
    let cz = x(f(pt[2])).fadd_m(ONE_AND_THREE_TWENTIETHS.get()).to_f32();
    let mut cpos = [cx.to_bits(), cy.to_bits(), cz.to_bits()];
    let mut cp = [0u32; 0x2C / 4];
    let hit = cc_process_los(pos(t), vbuf(&mut cpos), vbuf(&mut cp), vbuf(&mut l20e), 1, 0, 0, 1, 0, 1, 1, 0);
    let mut zero = [0u32; 3];
    if hit != 0 {
        cc_set_fixed(this.ptr(), vbuf(&mut cp), vbuf(&mut zero));
    } else {
        cc_set_fixed(this.ptr(), vbuf(&mut cpos), vbuf(&mut zero));
    }
    SYPHON_LATCH.set(1);
    None
}

/// Block 3d, the fixed position from the garage or the stairs (0x529209-0x529908).
fn ped_fixed_from_stairs_or_garage(this: Camera, stairs: GPtr<u8>, l11: bool) {
    let gar = this.to_garage_we_are_in().read();
    let mut l30 = [0u32; 3];
    let mut l40 = [0u32; 3];
    let mut l50 = [0u32; 3];
    let mut sel: u32 = 2;
    if !gar.is_none() {
        let mut doors = [tgt(this.ptr()).addr() as u32, 0u32]; // L20 = T, L3C
        let d = GPtr::from_raw(doors.as_mut_ptr()).cast::<u8>();
        find_doors_with_garage(GPtr::<u8>::from(gar), d, d.byte_add(4));
        let first = GPtr::<u8>::from_addr(doors[0] as usize);
        if !first.is_null() {
            sel = 1;
            let fp = pos(first);
            l30 = [rd::<u32>(fp, 0), rd::<u32>(fp, 4), 0];
        } else if doors[1] == 0 {
            sel = 1;
            let tp = pos(tgt(this.ptr()));
            l30[0] = rd::<u32>(tp, 0);
            l30[1] = rd::<u32>(tp, 4);
            l40[2] = 0;
        }
    } else {
        // stairs, no garage (0x5292D5)
        l30 = read3(cam(this.ptr()).ptr().byte_add(0x19C));
        sel = 1;
        if !stairs.is_null() {
            let mut c = [0u32; 3];
            let r = zone_centre(stairs, vbuf(&mut c));
            l50 = read3(r);
            let t = tgt(this.ptr());
            cc_vec_sub(vbuf(&mut l40), pos(t), vbuf(&mut l50));
            l40[2] = 0;
            cc_normalise(GPtr::<u8>::cast::<[f32;3]>(vbuf(&mut l40)));
            let mut l64 = [0u32; 3];
            let mut l24 = [0u32; 3];
            stairs_push_out(
                this.ptr(),
                stairs,
                vbuf(&mut l40),
                vbuf(&mut l30),
                vbuf(&mut l64),
                vbuf(&mut l24),
            );
        }
    }
    // 0x529507
    let gar = this.to_garage_we_are_in().read();
    if !gar.is_none() {
        let gx = x(rd::<f32>(GPtr::<u8>::from(gar), 0x2C))
            .fadd_m(rd::<f32>(GPtr::<u8>::from(gar), 0x28))
            .fmul_m(k(K_HALF))
            .to_f32();
        let gy = x(rd::<f32>(GPtr::<u8>::from(gar), 0x34))
            .fadd_m(rd::<f32>(GPtr::<u8>::from(gar), 0x30))
            .fmul_m(k(K_HALF))
            .to_f32();
        l50 = [gx.to_bits(), gy.to_bits(), 0];
    } else {
        l30[2] = 0;
        if stairs.is_null() {
            let t = tgt(this.ptr());
            let a = pos(t);
            let b = pos(t);
            l50 = [rd::<u32>(b, 0), x(rd::<f32>(a, 4)).to_f32().to_bits(), 0];
        }
    }
    let f = f32::from_bits;
    let src = if sel == 1 { l30 } else { l40 };
    let mut dv = [
        x(f(src[0])).fsub_m(f(l50[0])).to_f32().to_bits(),
        x(f(src[1])).fsub_m(f(l50[1])).to_f32().to_bits(),
        x(f(src[2])).fsub_m(f(l50[2])).to_f32().to_bits(),
    ];
    let t = tgt(this.ptr());
    let pt = read3(pos(t));
    let mut found = [0u8; 4];
    let gz = cc_find_ground_z(f32::from_bits(pt[0]), f32::from_bits(pt[1]), f32::from_bits(pt[2]), GPtr::from_raw(found.as_mut_ptr()), GPtr::NULL);
    let mut l3c = (gz as f32).to_bits();
    if found[0] == 0 {
        l3c = x(f(pt[2])).fsub_m(ONE_FIFTH.get()).to_f32().to_bits();
    }
    dv[2] = 0;
    let mut l24 = [0u32; 3];
    let dvp = vbuf(&mut dv);
    if sel == 1 {
        if this.to_garage_we_are_in().read().is_none() && l11 {
            cc_normalise(dvp.cast::<[f32;3]>());
            if !stairs.is_null() {
                let n = zone_extent(stairs);
                let k2 = xi(n).fmul_m(SEVEN_TENTHS.get()).fadd_m(THREE_POINT_SEVEN_FIVE.get()).to_f32().to_bits();
                cc_vec_s_mul(vbuf(&mut l24), f32::from_bits(k2), dvp);
                let mut r = [0u32; 3];
                cc_vec_add(vbuf(&mut r), vbuf(&mut l50), vbuf(&mut l24));
                l30 = r;
            } else {
                cc_vec_s_mul(vbuf(&mut l24), f32::from_bits(0x4070_0000), dvp);
                let mut r = [0u32; 3];
                cc_vec_add(vbuf(&mut r), vbuf(&mut l30), vbuf(&mut l24));
                l30 = r;
            }
        } else {
            cc_normalise(dvp.cast::<[f32;3]>());
            cc_vec_s_mul(vbuf(&mut l24), f32::from_bits(0x4150_0000), dvp);
            let mut r = [0u32; 3];
            cc_vec_add(vbuf(&mut r), vbuf(&mut l30), vbuf(&mut l24));
            l30 = r;
        }
    } else {
        cc_normalise(dvp.cast::<[f32;3]>());
        cc_vec_s_mul(vbuf(&mut l24), f32::from_bits(0x4150_0000), dvp);
        let mut r = [0u32; 3];
        cc_vec_add(vbuf(&mut r), vbuf(&mut l40), vbuf(&mut l24));
        l30 = r;
    }
    if (this.ped_zoom().read() as i32) == 4 && !l11 {
        l30 = l50;
        let pz = rd::<f32>(pos(ped0()), 8);
        let mut z = x(f(l50[2])).fadd_m(pz).fadd_m(TWO_POINT_1.get()).to_f32().to_bits();
        let gar = this.to_garage_we_are_in().read();
        if !gar.is_none() && !tjne(x(f(z)), x(rd::<f32>(GPtr::<u8>::from(gar), 0x2C)), 0x41) {
            z = rd::<u32>(GPtr::<u8>::from(gar), 0x2C);
        }
        l30[2] = z;
    } else {
        l30[2] = x(f(l3c)).fadd_m(THREE_POINT_ONE.get()).to_f32().to_bits();
    }
    let mut zero = [0u32; 3];
    cc_set_fixed(this.ptr(), vbuf(&mut l30), vbuf(&mut zero));
    this.garage_fixed_cam_position_set().write(true);
}

/// Block 3d doors (0x52990C): the door-based fixed camera when a garage is set.
fn ped_doors(this: GPtr<u8>) {
    let camera = Camera::from(this);
    let gar = GPtr::<u8>::from(camera.to_garage_we_are_in().read());
    if gar.is_null() {
        return;
    }
    let mut doors = [0u32; 2]; // L3C first, L20 second
    let d = GPtr::from_raw(doors.as_mut_ptr()).cast::<u8>();
    find_doors_with_garage(gar, d, d.byte_add(4));
    let first = GPtr::<u8>::from_addr(doors[0] as usize);
    let second = GPtr::<u8>::from_addr(doors[1] as usize);
    // L88 / L50 as the stairs-or-garage block left them: recomputed the same way (L88 = pos(T) at
    // FindGroundZ time, L50 = the garage centre since a garage is set)
    let t = tgt(this);
    let l88 = read3(pos(t));
    let gx = x(Garage::from(gar).max_x().read())
        .fadd_m(Garage::from(gar).min_x().read())
        .fmul_m(k(K_HALF))
        .to_f32();
    let gy = x(Garage::from(gar).max_y().read())
        .fadd_m(Garage::from(gar).min_y().read())
        .fmul_m(k(K_HALF))
        .to_f32();
    let l50 = [gx.to_bits(), gy.to_bits(), 0];
    doors_fixed_cam(this, first, second, l88, l50, 0x8CCF10, 0x8CCF0C);
}

/// Block 4d's loop over the ped's 16 scanned entities (0x52A1F6).
fn dead_player_mode(this: GPtr<u8>) -> u16 {
    let t = tgt(this);
    if etype(t) == 3 {
        let list = rd::<GPtr<u8>>(t, 0x47C).byte_add(0x130);
        for i in 0..16 {
            let e = rd::<GPtr<u8>>(list, 4 * i);
            if e.is_null() {
                continue;
            }
            let task = cc_find_active_task_by_type(rd::<GPtr<u8>>(e, 0x47C).byte_add(4), 0x44C);
            if task.is_null() {
                continue;
            }
            if rd::<GPtr<u8>>(task, 8) != ped0() {
                continue;
            }
            let mut d = [0u32; 3];
            let r = cc_vec_sub(vbuf(&mut d), pos(e), pos(t));
            let m = st0(cc_magnitude(r.cast::<u32>()));
            if tjnp(m, x(FOUR.get()), 0x05) {
                cam(this).reset_statics().write(true);
                return 0x20;
            }
        }
    }
    cam(this).reset_statics().write(true);
    0x1D
}

/// Block 6 (0x52A757-0x52B210): the mode decision while looking at the player.
fn looking_at_player(this: Camera, dx_in: u16, l10_in: bool, l11: bool, l13: bool) {
    let mut dx = dx_in;
    let mut l10 = l10_in;
    let ax_at = |this: GPtr<u8>| cam_mode(this);
    // a.
    let mut goto_c = false;
    if dx == 1 || dx == 0x10 || dx == 0x25 {
        l10 = true;
    } else if dx == 0x12 || dx == 0x16 {
        let m = cam_mode(this.ptr());
        if m == 1 || m == 0x10 || m == 0x25 {
            l10 = true;
        }
    } else if dx == 0xF {
        if cam_mode(this.ptr()) == 1 {
            l10 = true;
        }
        goto_c = true;
    }
    if !goto_c {
        // b.
        let mut b_done = false;
        if dx == 0x35 || dx == 0x37 || dx == 0x41 {
            let t = tgt(this.ptr());
            if !t.is_null() && etype(t) == 3 {
                let jet = !cc_task_jet_pack(rd::<GPtr<u8>>(t, 0x47C)).is_null();
                if req() == 0x35 && cam_mode(this.ptr()) == 4 && !jet {
                    let c = cam(this.ptr());
                    let t = tgt(this.ptr());
                    let tgo = rd::<GPtr<u8>>(t, 0x71C);
                    let a = if !tgo.is_null() {
                        let mut d = [0u32; 3];
                        cc_vec_sub(vbuf(&mut d), pos(tgo), pos(t));
                        let f = f32::from_bits;
                        x(f(d[0])).fchs().fpatan(x(f(d[1])))
                    } else {
                        st0(cc_get_heading(t))
                    };
                    let a = a.fsub_m(K_HALF_PI.get());
                    if heading_off(a, c.ptr()) {
                        l10 = true;
                    } else {
                        let mut d = [0u32; 3];
                        let r = cc_vec_sub(vbuf(&mut d), pos(t), this.camera_matrix().pos().ptr());
                        let m = st0(cc_magnitude(r.cast::<u32>()));
                        let q = x(PED_ZOOM_SMOOTHED.get())
                            .fadd_m(kd(0x858CA0))
                            .fmul_m(ONE_AND_A_HALF.get());
                        if !tjp(q, m, 0x05) {
                            l10 = true;
                        }
                    }
                    if USE_MOUSE_3RD_PERSON.get() != 0 {
                        l10 = false;
                    }
                    b_done = true;
                } else {
                    dx = req();
                    l10 = true;
                }
            }
        }
        if !b_done {
            if dx == 0x30 {
                if cam_mode(this.ptr()) != 0x31 {
                    l10 = true;
                }
            } else if dx == 0x31 && cam_mode(this.ptr()) != 0x30 {
                l10 = true;
            }
        }
    }
    // c. (0x52A994)
    let ax = ax_at(this.ptr());
    dx = req();
    if (ax == 0x30 && dx != 0x31) || (ax == 0x31 && dx != 0x30) {
        l10 = true;
    }
    // d-g.
    let mut goto_h = false;
    let mut goto_g = false;
    if dx == 1 || dx == 0x25 {
        let other = if dx == 1 { 0x25 } else { 1 };
        if ax == other || ax == 0x1D {
            l10 = false;
            goto_g = true;
        } else {
            goto_h = true;
        }
    } else if [
        0x10, 7, 0x22, 8, 0x33, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x29, 0x2D, 0x20, 0x21, 0x2E,
    ]
    .contains(&dx)
        && etype(tgt(this.ptr())) == 3
    {
        l10 = true;
        goto_h = true;
    } else if dx == 0xF {
        if this.player_is_in_garage().read_raw() != 1 {
            goto_g = true;
        } else {
            if ([7, 0x2D, 8, 0x33, 0x22, 0x25].contains(&ax)
                || l11
                || [0x10, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x29, 0x2E].contains(&ax))
                && !tgt(this.ptr()).is_null()
                && etype(tgt(this.ptr())) == 2
            {
                l10 = true;
            }
            goto_h = true;
        }
    } else if dx == 4 {
        let mut bl = false;
        if ax == 0x35 {
            let t = tgt(this.ptr());
            if cc_can_run_and_fire(t) != 0 && rd::<u32>(tgt(this.ptr()), 0x46C) & 0x0400_0000 == 0 {
                let t = tgt(this.ptr());
                let a = st0(cc_get_heading(t)).fsub_m(K_HALF_PI.get());
                if heading_off(a, cam(this.ptr()).into()) || rd::<u8>(t, 0x46C) & 1 == 0 {
                    bl = true;
                }
                dx = req();
                if USE_MOUSE_3RD_PERSON.get() != 0 {
                    bl = false;
                    this.just_came_out_of_garage().write(true);
                }
            } else {
                dx = req();
            }
        }
        let c = cam(this.ptr());
        let m = c.mode().read();
        const A: [u16; 19] = [
            0x10, 7, 0x22, 8, 0x33, 0x1D, 0x20, 0x21, 0x1E, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x29, 0x2D, 1,
            0x25, 0x2E,
        ];
        if (A.contains(&m) || bl || l13) && !this.just_came_out_of_garage().read() {
            if [
                7, 8, 0x33, 0x22, 0x10, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x29, 0x2D, 0x2E,
            ]
            .contains(&m)
            {
                let b = st0(cc_atan_xy(c.front().x().read(), c.front().y().read())).fsub_m(K_HALF_PI.get());
                wr::<f32>(tgt(this.ptr()), 0x558, b.to_f32());
                wr::<f32>(tgt(this.ptr()), 0x55C, b.to_f32());
            }
            let c = cam(this.ptr());
            this.use_transition_beta().write(true);
            l10 = true;
            let v = if c.mode().read() == 0x25 {
                let mut l14 = [0u32; 3];
                cc_vec_sub(vbuf(&mut l14), cam(this.ptr()).ptr().byte_add(0x19C), pos(ped0()));
                l14[2] = 0;
                cc_normalise(GPtr::<u8>::cast::<[f32;3]>(vbuf(&mut l14)));
                cc_atan_xy(f32::from_bits(0x3A83_126F), f32::from_bits(0x3F80_0000)) as f32
            } else {
                st0(cc_atan_xy(c.front().x().read(), c.front().y().read()))
                    .fadd_m(K_PI.get())
                    .to_f32()
            };
            dx = req();
            cam(this.ptr()).transition_beta().write(v);
        }
        goto_h = true;
    } else if [0x26, 0x20, 0x21, 0x1D].contains(&dx) {
        l10 = true;
        goto_h = true;
    } else {
        goto_g = true;
    }
    if goto_g && !goto_h && ax == 0x1D {
        l10 = true;
    }
    // h. (0x52ADD6)
    let c = cam(this.ptr());
    let bp = c.mode().read();
    if dx != bp && c.cam_target_entity().get().is_null() {
        l10 = true;
    }
    let bl = this.player_is_in_garage().read();
    if bl {
        let gar = this.to_garage_we_are_in().read();
        if !gar.is_none() {
            let ty = rd::<u8>(GPtr::<u8>::from(gar), 0x4C);
            if (ty == 2 || ty == 3 || ty == 4) && {
                let t = tgt(this.ptr());
                etype(t) == 2 && rd::<u16>(t, 0x22) == 0x1A7 && dx != bp
            } {
                l10 = true;
            }
        }
        let e = c.cam_target_entity().get();
        if !e.is_null() {
            let p = Vector::from(pos(e.ptr()));
            let ax_ = x(p.x().read()).fsub_m(this.fixed_mode_source().x().read());
            let ay = x(p.y().read()).fsub_m(this.fixed_mode_source().y().read());
            let az = x(p.z().read()).fsub_m(this.fixed_mode_source().z().read());
            let p = Vector::from(pos(e.ptr()));
            let bx = x(p.x().read()).fsub_m(c.source().x().read());
            let by = x(p.y().read()).fsub_m(c.source().y().read());
            let bz = x(p.z().read()).fsub_m(c.source().z().read());
            let s = bx.fmul(ax_).fadd(bz.fmul(az)).fadd(by.fmul(ay));
            if !tjp(s, x(k(K_ZERO)), 0x05) {
                l10 = true;
            }
        }
    }
    // i. switch (0x52AEC8)
    let trans = this.transition_state().read();
    if dx != bp && (l10 || !trans) {
        if l10 {
            jump_cut_6j(this, bl, dx);
        } else if !this.wait_for_interpol_to_finish().read() {
            this.start_transition(u32::from(dx));
        }
        return;
    }
    if trans && dx != bp {
        let mut dxe = u32::from(dx);
        if !(this.wait_for_interpol_to_finish().read() || !this.looking_at_player().read()) {
            let f = |o: isize, m: isize| {
                x(rd::<f32>(pos(ped0()), o))
                    .fsub_m(rd::<f32>(this.ptr(), m))
                    .to_f32()
                    .to_bits()
            };
            let mut d = [f(0, 0x9A4), f(4, 0x9A8), f(8, 0x9AC)];
            let t = tgt(this.ptr());
            let far = !t.is_null() && etype(t) == 3 && {
                let m = st0(cc_magnitude(GPtr::<u8>::cast::<u32>(vbuf(&mut d))));
                !tjne(m, x(SEVENTEEN_POINT_FIVE.get()), 0x41)
            };
            dxe = u32::from(req());
            if far && (dxe as u16 == 0xB || dxe as u16 == 0x1C) {
                this.wait_for_interpol_to_finish().write(true);
            }
        }
        if this.wait_for_interpol_to_finish().read_raw() != 1 {
            this.doing_special_interp().write(true);
            this.start_transition(dxe);
        }
        return;
    }
    if dx == 0xF && tgt(this.ptr()) != cam(this.ptr()).cam_target_entity().get().ptr() && bl {
        if trans {
            this.doing_special_interp().write(true);
        }
        this.start_transition(0xF);
    }
}

/// Block 6j, the jump cut (0x52AF2B).
fn jump_cut_6j(this: Camera, bl: bool, dx: u16) {
    let dx = jump_cut_dx(this.ptr(), bl, dx);
    cam(this.ptr()).mode().write(dx);
    this.just_switched().write(true);
    let lav = this.looking_at_vector().read_raw();
    jump_cut_copies(this.ptr(), Some(lav));
    this.car_zoom_smoothed().write(this.car_zoom_base().read());
    this.ped_zoom_smoothed().write(this.ped_zoom_base().read());
    this.transition_state().write(false);
    this.doing_special_interp().write(false);
    this.start_inter_script().write(false);
    cam(this.ptr()).reset_statics().write(true);
}

fn jump_cut_dx(this: GPtr<u8>, bl: bool, dx: u16) -> u16 {
    let camera = Camera::from(this);
    if !(bl && camera.just_came_out_of_garage().read_raw() == 0)
        && ![4, 0x22, 7, 8, 0x33, 0x2E, 0xB, 0x10, 0x1C, 0x23].contains(&dx)
        && USE_MOUSE_3RD_PERSON.get() == 0
    {
        Camera::from(this).set_camera_directly_behind_for_follow_ped_cam_on_a_string();
        return req();
    }
    dx
}

/// Block 7 (0x52B215-0x52B4F5): not looking at the player.
fn not_looking_at_player(this: Camera, dx_in: u16) {
    let mut dx = dx_in;
    let mut bl = false;
    let mut l13 = false;
    if this.enable1rst_person_cam_cntrls_script().read_raw() == 1 || this.allow1rst_person_weapons_camera().read_raw() == 1 {
        if dx == 0x10 {
            if cam_mode(this.ptr()) != dx {
                bl = true;
            }
        } else {
            let wm = this.player_weapon_mode().mode().read();
            if (wm == 7 || wm == 0x10 || wm == 8 || wm == 0x33)
                && pad_get_target(pad()) != 0
                && this.allow1rst_person_weapons_camera().read()
            {
                bl = true;
                l13 = true;
            } else if cam_mode(this.ptr()) != this.mode_to_go_to().read() {
                this.start_inter_script().write(true);
                this.type_of_switch().write(2);
                let p = pad();
                wr::<u8>(p, 0x10E, rd::<u8>(p, 0x10E) & 0xFE);
            }
            dx = req();
        }
    }
    let trans = this.transition_state().read();
    let scr = this.start_inter_script().read_raw() == 1;
    if scr && this.type_of_switch().read() == 1 {
        let m = this.mode_to_go_to().read();
        set_req(m);
        if trans {
            this.doing_special_interp().write(true);
        }
        this.start_transition(u32::from(m));
        return;
    }
    if !((scr && this.type_of_switch().read() == 2) || bl) {
        return;
    }
    this.transition_state().write(false);
    this.doing_special_interp().write(false);
    let m = if this.enable1rst_person_cam_cntrls_script().read_raw() == 1 && dx == 0x10 {
        dx
    } else if l13 {
        this.player_weapon_mode().mode().read()
    } else {
        this.mode_to_go_to().read()
    };
    cam(this.ptr()).mode().write(m);
    this.just_switched().write(true);
    cam(this.ptr()).reset_statics().write(true);
    let lav = this.looking_at_vector().read_raw();
    jump_cut_copies(this.ptr(), Some(lav));
    this.just_switched().write(true);
    this.car_zoom_smoothed().write(this.car_zoom_base().read());
    this.ped_zoom_smoothed().write(this.ped_zoom_base().read());
}

/// Block 8 (0x52B4FB-0x52B725).
fn tail(this: Camera, l12: bool, l90: i32) {
    this.start_inter_script().write(false);
    if cam(this.ptr()).cam_target_entity().get().is_null() {
        cam(this.ptr()).cam_target_entity().set(tgt(this.ptr()).into());
        let slot = cam(this.ptr()).ptr().byte_add(0x21C);
        register_reference(rd::<GPtr<u8>>(slot, 0).into(), slot);
    }
    let m = cam_mode(this.ptr());
    let vis_path = m == 0x11 || (etype(tgt(this.ptr())) == 3 && [0x10, 7, 0x22, 0x2E, 0x2D, 8, 0x33].contains(&m));
    if vis_path {
        if rd::<u8>(ped0(), 0x1C) & 0x80 != 0 {
            let p = ped0();
            wr::<u32>(p, 0x1C, rd::<u32>(p, 0x1C) & 0xFFFF_FF7F);
            let h = cc_task_hold(rd::<GPtr<u8>>(ped0(), 0x47C), 0);
            if !h.is_null() {
                let o = rd::<GPtr<u8>>(h, 8);
                if !o.is_null() {
                    wr::<u32>(o, 0x1C, rd::<u32>(o, 0x1C) & 0xFFFF_FF7F);
                }
            }
        }
    } else {
        let p = ped0();
        wr::<u32>(p, 0x1C, rd::<u32>(p, 0x1C) | 0x80);
    }
    if cam_mode(this.ptr()) == 0xF {
        let p = ped0();
        let f = rd::<u32>(p, 0x1C);
        let v = u32::from(G_PLAYER_PED_VISIBLE.get()) << 7;
        wr::<u32>(p, 0x1C, f ^ ((v ^ f) & 0x80));
    }
    let mut bl = false;
    if !l12 && (this.who_is_in_control_of_the_camera().read() as i32) == 2 {
        this.restore_with_jump_cut();
        bl = true;
        this.cam_directly_behind().write(true);
        let p = ped0();
        if !p.is_null() {
            let m = rd::<GPtr<u8>>(p, 0x14);
            let a = cc_atan_xy(f32::from_bits(rd::<u32>(m, 0x10)), f32::from_bits(rd::<u32>(m, 0x14)));
            this.ped_orient_for_behind_or_in_front().write(a as f32);
        }
    }
    let m = cam_mode(this.ptr());
    if (l90 != i32::from(m as i16) || bl || m == 4 || m == 0x12)
        && pad_540530(pad()) != 0
        && REPLAY_MODE.get() != 1
        && (this.looking_at_player().read_raw() == 1 || (this.who_is_in_control_of_the_camera().read() as i32) == 2)
        && !this.wide_screen_on().read()
        && (this.who_is_in_control_of_the_camera().read() as i32 != 2 || (BYTE_B6EC34.get() == 1 && rd::<u16>(pad(), 0x10E) == 0))
    {
        cc_report_frontend_audio(GPtr::from_addr(AUDIO_ENGINE), 0x20, f32::from_bits(0), f32::from_bits(K_ONE));
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_CAMERA_CAM_CONTROL];

/// This module's globals (none: all through `g`).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
