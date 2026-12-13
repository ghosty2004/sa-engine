//! STD-6: `CCamera::Process` (0x52B730), the per-frame camera update. Ported from the 1.0 US bytes;
//! `docs/re/specs/CAM/CCamera.md` (0x52B730) as the reading aid (its step numbers are used below).
//!
//! The original's stack frame is modelled by `fr` (offsets are the frame's, ESP after the four register
//! pushes, so `B+0x30` is `src`): the callees get pointers into it exactly as the original passes them.
//! Slots the original leaves uninitialised on some paths (the transition with `fS > 1` / NaN, spec open
//! question 2) read 0 here.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{active_cam, cam_of, ftol32, g, k, rd, the_camera, wr, x};
use sa_core::bindings::camera_process_fade as process_fade;
use sa_core::bindings::camera_process_music_fade as process_music_fade;
use sa_core::bindings::cross_product;
use sa_core::bindings::draw_set_fov;
use sa_world::bindings::entity_register_reference as register_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::rw_camera_set_far_clip_plane;
use sa_core::bindings::rw_camera_set_near_clip_plane;
use sa_core::bindings::vector_normalise as normalise;
use sa_pop::bindings::cam_stairs_for_player;
use sa_world::bindings::process_line_of_sight;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_sub;
use crate::bindings::calculate_derived_values;
use sa_core::bindings::get_atan_of_xy;
use sa_world::bindings::get_water_level;
use sa_world::bindings::vector_mul_scalar as vector_scale;
use crate::views::Camera;
use sa_core::view::View;
use crate::data::{UNKNOWN_B6EC30, UNKNOWN_B70142};
use sa_core::common::DRAW_FOV;
use sa_core::timer::TIME_MS;
use sa_pop::globals::LOD_DIST_SCALE;
use sa_core::shared_globals::CUTSCENE_RUNNING;
use sa_anim::globals::B5F853;
use sa_pop::globals::FAR_CLIP_Z;
use sa_pop::globals::NEAR_CLIP_Z;
use sa_pop::globals::DRUNKNESS;
use sa_core::shared_globals::UNDER_WATERNESS;
use sa_pop::globals::WEATHER_WATER_DEPTH;
orig! {
    /// `CCollision::ResetMadeInvisibleObjects()` (0x415540)
    fn reset_made_invisible_objects() = cdecl 0x415540 => unported;
}

/// 0.0 (0x858B50)
const K_0: Global<f32> = sa_core::rdata::ZERO;
/// 1.0 (0x858624)
const K_1: Global<f32> = sa_core::rdata::ONE;
/// 0.5 (0x858B8C)
const K_HALF: Global<f32> = sa_core::rdata::HALF;
/// pi (0x858CB8)
const K_PI: Global<f32> = sa_core::rdata::PI;
/// 2 pi (0x858CBC)
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
/// -pi (0x858CC0)
const K_MPI: Global<f32> = sa_core::rdata::MINUS_PI;
/// 0.3 (0x858C24)
const K_SWITCH: Global<f32> = sa_core::rdata::THREE_TENTHS;
/// 2^32 (0x858C54), the unsigned `fild` fix-up
const K_2P32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
/// 1.3 (0x8CCF20, `.data`), the minimum source distance from the target while interpolating
const K_MIN_DIST: u32 = 0x3FA6_6666;
/// pi / 180 (0x8595EC)
const K_DEG2RAD: Global<f32> = sa_core::rdata::PI_OVER_180;
/// -0.02 (0x85904C)
const K_DRUNK_SRC: Global<f32> = sa_core::rdata::MINUS_ONE_FIFTIETH;
/// 0.05 (0x858C28)
const K_DRUNK_UP: Global<f32> = sa_core::rdata::ONE_TWENTIETH;
/// -0.1 (0x858EF4)
const K_DRUNK_FRONT: Global<f32> = sa_core::rdata::MINUS_ONE_TENTH;
/// 5.0 (0x858C80)
const K_DRUNK_STEP: Global<f32> = sa_core::rdata::FIVE;
/// 0.00028 (0x863280)
const K_SHAKE_DECAY: Global<f32> = crate::data::ZERO_POINT_00028;
/// 2.0 (0x858CA0)
const K_2: Global<f32> = sa_core::rdata::TWO;
/// 0.1 (0x858B1C)
const K_01: Global<f32> = sa_core::rdata::ONE_TENTH;
/// -255.0 (0x86327C)
const K_M255: Global<f32> = crate::data::MINUS_TWO_HUNDRED_FIFTY_FIVE;
/// 0.2 (0x858CC4)
const K_02: Global<f32> = sa_core::rdata::ONE_FIFTH;
/// 70.0 (0x858CE0)
const K_70: Global<f32> = sa_core::rdata::SEVENTY;
/// 100.0 (0x858628)
const K_100: Global<f32> = sa_core::rdata::HUNDRED;
/// 0.01 (0x858C58)
const K_001: Global<f32> = sa_core::rdata::ONE_HUNDREDTH;
/// 0.4 (0x858EE8)
const K_04: Global<f32> = sa_core::rdata::TWO_FIFTHS;
/// 0.6 (0x858CC8)
const K_06: Global<f32> = sa_core::rdata::THREE_FIFTHS;
/// 0.8333333 (0x863278)
const K_5_6: Global<f32> = crate::data::FIVE_SIXTHS;

/// `Scene.m_pRwCamera` (0xC1703C).
const SCENE_CAMERA: usize = 0xC1703C;

/// `fild dword` of an unsigned value: + 2^32 when the sign bit is set.
fn fild_u(v: u32) -> X87 {
    let r = X87::from_i32(v as i32);
    if (v as i32) < 0 { r.fadd_m(K_2P32.get()) } else { r }
}

/// `(i + 1) % 2` with the original's signed-modulo idiom (`and 0x80000001; jns; dec; or -2; inc`).
fn other_cam(i: u8) -> i32 {
    (i32::from(i) + 1) % 2
}

/// `GetATanOfXY(front.x, front.y)` unless both are 0 (`test ah,0x44; jp` on each): step 6's beta.
fn front_beta(cam: GPtr<u8>) -> f32 {
    let (fx, fy) = (rd::<f32>(cam, 0x190), rd::<f32>(cam, 0x194));
    let z = x(K_0.get());
    if x(fx).fcom(z).test_parity(0x44) || x(fy).fcom(z).test_parity(0x44) {
        X87::from_f64_exact(get_atan_of_xy(f32::from_bits(fx.to_bits()), f32::from_bits(fy.to_bits()))).to_f32()
    } else {
        0.0
    }
}

/// `0.5 - cos(u * pi) * 0.5` (`fmul pi; fcos; fmul 0.5; fsubr 0.5`).
fn ease(u: X87) -> X87 {
    u.fmul_m(K_PI.get()).fcos().fmul_m(K_HALF.get()).fsubr_m(K_HALF.get())
}

#[hook]
impl Camera {
    /// Thiscall, plain `ret`. See the module docs and the spec's steps.
    #[hook(addr = 0x52B730, conv = thiscall, name = "CCamera::Process", expect = "81 EC A0 00 00 00 53 55 56 57 8B F1", this = "CCamera",
           route = "L2", hazards = "none", recs = "new-game")]
    #[allow(clippy::too_many_lines)]
    pub fn process(self) {
        let mut fr = [0u32; 0x30];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        let f = |o: isize| rd::<f32>(b, o);
        let p = |o: isize| b.byte_add(o);
        let set = |o: isize, v: X87| wr::<f32>(b, o, v.to_f32());
        let setf = |o: isize, v: f32| wr::<f32>(b, o, v);
        let copy3 = |dst: GPtr<u8>, src: GPtr<u8>| {
            for i in 0..3 {
                wr::<u32>(dst, i * 4, rd::<u32>(src, i * 4));
            }
        };
        let pos_of = |e: GPtr<u8>| {
            let m: GPtr<u8> = rd(e, 0x14);
            if m.is_null() { e.byte_add(4) } else { m.byte_add(0x30) }
        };
        let now = || TIME_MS.get();
        let scene_cam = || g::<GPtr<u8>>(SCENE_CAMERA).read();

        // 1.
        reset_made_invisible_objects();
        setf(0x58, 0.0);
        self.just_switched().write(false);
        copy3(self.real_previous_camera_position().ptr(), pos_of(self.ptr()));
        // 2.
        if self.looking_at_player().read_raw() == 1 || self.target_just_been_on_train().read_raw() == 1 || (self.who_is_in_control_of_the_camera().read() as i32) == 2 {
            self.update_target_entity();
        }
        // 3.
        let target_slot = self.target_entity().ptr();
        if !self.target_entity().is_some() {
            let ped = find_player_ped(-1);
            wr(self.ptr(), 0x958, ped);
            register_reference(ped.into(), target_slot);
        }
        for j in [None, Some(())] {
            let i = i32::from(self.active_cam().read());
            let i = if j.is_some() { other_cam(i as u8) } else { i };
            let slot = cam_of(self, i).ptr().byte_add(0x21C);
            if rd::<u32>(slot, 0) == 0 {
                wr::<u32>(slot, 0, self.target_entity().bits().read());
                register_reference(rd(slot, 0), slot);
            }
        }
        // 4.
        self.cam_control();
        let tc = the_camera();
        tc.process_vector_move_linear();
        tc.process_vector_track_linear();
        tc.process_fov_lerp();
        if self.fading().read() {
            process_fade(self.ptr());
        }
        if self.music_fading().read() {
            process_music_fade(self.ptr());
        }
        if self.wide_screen_on().read() {
            self.process_wide_screen_on();
        }
        // 5.
        rw_camera_set_near_clip_plane(scene_cam(), f32::from_bits(0x3E99_999A));
        // 6.
        setf(0x1C, front_beta((active_cam(self)).ptr()));
        active_cam(self).process();
        setf(0x20, front_beta((active_cam(self)).ptr()));
        // 7.
        if self.transition_state().read() && now() > self.time_transition_start().read().wrapping_add(self.transition_duration().read()) {
            self.transition_state().write(false);
            self.doing_special_interp().write(false);
            self.wait_for_interpol_to_finish().write(false);
        }
        // 8.
        if self.use_near_clip_script().read() {
            rw_camera_set_near_clip_plane(scene_cam(), self.near_clip_script().read());
        }
        // 9.
        let mut d = x(f(0x20)).fsub_m(f(0x1C));
        while !d.fcom(x(K_PI.get())).test_any(0x01) {
            d = d.fsub_m(K_2PI.get());
        }
        while !d.fcom(x(K_MPI.get())).test_parity(0x05) {
            d = d.fadd_m(K_2PI.get());
        }
        if !d.fabs().fcom(x(K_SWITCH.get())).test_any(0x41) {
            self.just_switched().write(true);
        }
        // 10.
        let mut vehicle_target = false;
        if active_cam(self).direction_was_looking().read() != 3 {
            let t: GPtr<u8> = rd(self.ptr(), 0x958);
            if rd::<u8>(t, 0x36) & 7 == 2 {
                vehicle_target = true;
            }
        }
        // 11.
        let t = fild_u(now());
        if !t.fcom(x(self.end_shake_time().read())).test_parity(0x41) {
            let num = t.fsub_m(self.start_shake_time().read());
            let den = x(self.end_shake_time().read()).fsub_m(self.start_shake_time().read());
            self.process_shake_float(num.fdiv(den).to_f32());
        }
        // 12.
        if self.transition_state().read() && !vehicle_target {
            transition(self, b);
        } else {
            // 12a.
            let cam = active_cam(self);
            copy3(p(0x30), cam.source().ptr());
            copy3(p(0x24), cam.up().ptr());
            if self.move_cam_to_avoid_geom().read() {
                for i in 0..3 {
                    set(0x30 + i * 4, x(f(0x30 + i * 4)).fadd_m(rd(self.ptr(), 0x8FC + i * 4)));
                }
                for i in 0..3 {
                    set(0x10 + i * 4, x(rd(cam.ptr(), 0x148 + i * 4)).fsub_m(f(0x30 + i * 4)));
                }
                copy3(p(0x3C), p(0x10));
                normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
                cross_product(p(0x10), p(0x3C), p(0x24));
                normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x10)));
                cross_product(p(0x78), p(0x10), p(0x3C));
                copy3(p(0x24), p(0x78));
                normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
            } else {
                copy3(p(0x3C), cam.front().ptr());
            }
            wr::<u8>(GPtr::from_addr(0xB70143), 0, 0);
            setf(0x58, active_cam(self).fov().read());
        }
        // 13.
        if self.transition_state().read()
            && !self.looking_at_vector().read()
            && self.looking_at_player().read_raw() == 1
            && cam_stairs_for_player() == 0
            && !self.player_is_in_garage().read()
        {
            wr::<u32>(b, 0x20, 0);
            let pos = pos_of(rd(self.ptr(), 0x958));
            if process_line_of_sight(pos, p(0x30), p(0x84), p(0x20), 1, 0, 0, 1, 0, 1, 1, 0) != 0 {
                copy3(p(0x30), p(0x84));
                rw_camera_set_near_clip_plane(scene_cam(), f32::from_bits(0x3D4C_CCCD));
            }
        }
        // 14.
        let drunk = DRUNKNESS.ptr().cast::<f32>();
        if !x(drunk.read()).fcom(x(K_0.get())).test_any(0x41) {
            let phase = UNKNOWN_B6EC30.ptr();
            let kd = x(drunk.read()).fmul_m(K_DRUNK_SRC.get());
            let a = x(phase.read()).fmul_m(K_DEG2RAD.get());
            let c = a.fcos();
            setf(0x20, c.to_f32());
            set(0x30, c.fmul(kd).fadd_m(f(0x30)));
            let s = a.fsin();
            setf(0x1C, s.to_f32());
            set(0x38, s.fmul(kd).fadd_m(f(0x38)));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
            let ku = x(drunk.read()).fmul_m(K_DRUNK_UP.get());
            set(0x24, x(f(0x20)).fmul(ku).fadd_m(f(0x24)));
            set(0x28, x(f(0x1C)).fmul(ku).fadd_m(f(0x28)));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
            let kf = x(drunk.read()).fmul_m(K_DRUNK_FRONT.get());
            set(0x3C, x(f(0x20)).fmul(kf).fadd_m(f(0x3C)));
            set(0x40, x(f(0x1C)).fmul(kf).fadd_m(f(0x40)));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
            cross_product(p(0x78), p(0x3C), p(0x24));
            copy3(p(0x5C), p(0x78));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x5C)));
            cross_product(p(0x78), p(0x5C), p(0x3C));
            copy3(p(0x24), p(0x78));
            normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
            phase.write(x(phase.read()).fadd_m(K_DRUNK_STEP.get()).to_f32());
        }
        // 15.
        cross_product(p(0x78), p(0x24), p(0x3C));
        copy3(self.camera_matrix().ptr(), p(0x78));
        copy3(self.camera_matrix().forward().ptr(), p(0x3C));
        copy3(self.camera_matrix().up().ptr(), p(0x24));
        copy3(self.camera_matrix().pos().ptr(), p(0x30));
        // 16.
        let el = fild_u(now().wrapping_sub(self.cam_shake_start().read()));
        let force = el.fmul_m(K_SHAKE_DECAY.get()).fsubr_m(self.cam_shake_force().read());
        setf(0x1C, force.to_f32());
        if force.fcom(x(K_2.get())).test_parity(0x05) {
            setf(0x1C, 2.0);
        } else if x(f(0x1C)).fcom(x(K_0.get())).test_any(0x41) {
            setf(0x1C, 0.0);
        }
        let force = f(0x1C);
        let r = (sa_core::orig::at_site(0x52C841, sa_core::crt::rand) as u32) & 0xFFFF;
        let kk = x(force).fmul_m(K_01.get());
        for (i, sh) in [0u32, 4, 8].into_iter().enumerate() {
            let n = ((r >> sh) & 0xF) as i32 - 7;
            let o = 0x9A4 + i as isize * 4;
            wr::<f32>(self.ptr(), o, X87::from_i32(n).fmul(kk).fadd_m(rd(self.ptr(), o)).to_f32());
        }
        if !kk.fcom(x(K_0.get())).test_any(0x41) && self.blur_type().read() != 1 {
            let v = 25 - ftol32(x(force).fmul_m(K_M255.get()));
            self.motion_blur_add_alpha().write(v.min(150) as u32);
        }
        // 17.
        let flag = UNKNOWN_B70142.ptr();
        let mut blur = false;
        if active_cam(self).mode().read() == 0x10 && !find_player_vehicle(-1, 0).is_null() {
            let m: GPtr<u8> = rd(find_player_vehicle(-1, 0), 0x14);
            if !x(rd(m, 0x28)).fcom(x(K_02.get())).test_parity(0x05) {
                blur = true;
            }
        }
        if blur {
            self.blur_red().write(0xFF);
            self.blur_green().write(0xFF);
            self.blur_blue().write(0xFF);
            self.blur_type().write(1);
            self.motion_blur().write(0xF0);
            flag.write(1);
        } else if flag.read() != 0 {
            flag.write(0);
        }
        // 18.
        draw_set_fov(f32::from_bits(rd::<u32>(b, 0x58)));
        calculate_derived_values(self.ptr(), 0, 1);
        self.copy_camera_matrix_to_rw_cam(0);
        copy3(self.game_cam_pos().into(), self.camera_matrix().pos().into());
        self.update_sound_distances();
        // 19.
        if CUTSCENE_RUNNING.get() != 0 && B5F853.get() == 0 {
            self.lod_dist_multiplier().write(1.0);
        } else {
            self.lod_dist_multiplier().write(x(K_70.get()).fdiv_m(DRAW_FOV.get()).to_f32());
        }
        self.generation_dist_multiplier().write(self.lod_dist_multiplier().read());
        self.lod_dist_multiplier().write(x(LOD_DIST_SCALE.ptr().cast::<f32>().read()).fmul_m(self.lod_dist_multiplier().read()).to_f32());
        // 20.
        let sc = scene_cam();
        let far = X87::from_i32(ftol32(x(rd(sc, 0x84)).fmul_m(K_100.get()))).fmul_m(K_001.get());
        rw_camera_set_far_clip_plane(sc, f32::from_bits(far.to_f32().to_bits()));
        let rw: GPtr<u8> = rd(self.ptr(), 0x954);
        NEAR_CLIP_Z.set(rd(rw, 0x80));
        let rw: GPtr<u8> = rd(self.ptr(), 0x954);
        FAR_CLIP_Z.set(rd(rw, 0x84));
        // 21.
        if self.just_initialized().read_raw() == 1 || self.just_switched().read_raw() == 1 {
            copy3(self.previous_camera_position().into(), self.camera_matrix().pos().into());
            self.just_initialized().write(false);
        }
        let dx = x(self.camera_matrix().pos().x().read()).fsub_m(self.previous_camera_position().x().read());
        let dy = x(self.camera_matrix().pos().y().read()).fsub_m(self.previous_camera_position().y().read());
        let dz = x(self.camera_matrix().pos().z().read()).fsub_m(self.previous_camera_position().z().read());
        let frames = (self.num_frames_so_far().read() as i32).wrapping_add(1);
        let n = self.work_out_speed_this_num_frames().read() as i32;
        self.num_frames_so_far().write(frames as u32);
        let dist = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
        let sum = dist.fadd_m(self.camera_speed_so_far().read());
        self.camera_speed_so_far().write(sum.to_f32());
        if frames == n {
            self.camera_speed_so_far().write(0.0);
            self.num_frames_so_far().write(0);
            self.camera_average_speed().write(sum.fdiv(X87::from_i32(n)).to_f32());
        }
        copy3(self.previous_camera_position().into(), self.camera_matrix().pos().into());
        // 22.
        let o = x(self.orientation().read()).fadd_m(K_PI.get()).to_f32();
        let cam = active_cam(self);
        if cam.direction_was_looking().read() != 3 && cam.mode().read() != 0x25 {
            copy3(cam.source().into(), cam.source_before_look_behind().into());
            self.orientation().write(o);
        }
        if self.transition_state().read() {
            let a = self.active_cam().read();
            let cj = cam_of(self, other_cam(a));
            let tj: GPtr<u8> = rd(cj.ptr(), 0x21C);
            let te: GPtr<u8> = rd(self.ptr(), 0x958);
            if !tj.is_null()
                && !te.is_null()
                && rd::<u8>(te, 0x36) & 7 == 3
                && rd::<u8>(tj, 0x36) & 7 != 2
                && rd::<u16>((cam_of(self, i32::from(a))).ptr(), 0xC) != 0x25
                && rd::<u32>(cj.ptr(), 0x28) != 3
            {
                copy3(cj.ptr().byte_add(0x19C), cam_of(self, i32::from(a) % 2).ptr().byte_add(0x1A8));
                self.orientation().write(o);
            }
        }
        // 23.
        self.camera_just_restored().write(false);
        self.move_cam_to_avoid_geom().write(false);
        // 24.
        let m: GPtr<u8> = rd(self.ptr(), 0x14);
        let (fx, fy, fz) = if m.is_null() {
            let h = self.placement().heading().read();
            setf(0x18, 0.0);
            let fx = x(h).fsin().fchs();
            setf(0x14, x(h).fcos().to_f32());
            (fx, f(0x14), f(0x18))
        } else {
            copy3(p(0x10), m.byte_add(0x10));
            (x(f(0x10)), f(0x14), f(0x18))
        };
        let fx = fx.fmul_m(K_04.get());
        let fy = x(fy).fmul_m(K_04.get());
        setf(0x74, x(fz).fmul_m(K_04.get()).to_f32());
        let pos = pos_of(self.ptr());
        set(0x10, fx.fadd_m(rd(pos, 0)));
        set(0x14, fy.fadd_m(rd(pos, 4)));
        set(0x18, x(f(0x74)).fadd_m(rd(pos, 8)));
        let qz = f(0x18);
        let under = UNDER_WATERNESS.ptr();
        if get_water_level(f32::from_bits(rd(b, 0x10)), f32::from_bits(rd(b, 0x14)), f32::from_bits(rd(b, 0x18)), p(0x68), 1, GPtr::NULL) == 0
            || !x(qz).fsub_m(K_06.get()).fcom(x(f(0x68))).test_any(0x41)
        {
            under.write(0.0);
            return;
        }
        let lvl = f(0x68);
        let depth = x(lvl).fsub_m(qz);
        let wd = WEATHER_WATER_DEPTH.ptr();
        if x(K_0.get()).fcom(depth).test_any(0x41) {
            wd.write(depth.to_f32());
        } else {
            wd.write(0.0);
        }
        if !x(qz).fadd_m(K_06.get()).fcom(x(lvl)).test_parity(0x05) {
            under.write(1.0);
        } else {
            let v = x(lvl).fsub_m(K_06.get()).fsubr_m(qz).fmul_m(K_5_6.get()).fsubr_m(K_1.get());
            under.write(v.to_f32());
        }
    }
}

/// Step 12b (0x52BA84-0x52C3D4): the interpolated source / target / up / FOV while
/// `m_bTransitionState` is set, then `CCam::KeepTrackOfTheSpeed`. `b` is the frame (see the module docs).
#[allow(clippy::too_many_lines)]
fn transition(this: Camera, b: GPtr<u8>) {
    let f = |o: isize| rd::<f32>(b, o);
    let p = |o: isize| b.byte_add(o);
    let set = |o: isize, v: X87| wr::<f32>(b, o, v.to_f32());
    let setf = |o: isize, v: f32| wr::<f32>(b, o, v);
    let copy3 = |dst: GPtr<u8>, src: GPtr<u8>| {
        for i in 0..3 {
            wr::<u32>(dst, i * 4, rd::<u32>(src, i * 4));
        }
    };
    let tf = |o: isize| rd::<f32>(this.ptr(), o);
    let zero = x(K_0.get());
    let now = TIME_MS.get();

    let dur = this.transition_duration().read();
    let mut el = now.wrapping_sub(this.time_transition_start().read());
    if el >= dur {
        el = dur;
    }
    let elx = fild_u(el);
    setf(0x1C, elx.fdiv(fild_u(dur)).to_f32());
    let mut ft = elx.fdiv(fild_u(this.transition_duration_target_coors().read()));
    if !ft.fcom(zero).test_parity(0x05) {
        ft = zero;
    } else if !ft.fcom(x(K_1.get())).test_any(0x41) {
        ft = x(K_1.get());
    }
    // Target.
    let c18 = tf(0xC18);
    if !ft.fcom(x(c18)).test_parity(0x41) {
        let u = if x(c18).fcom(zero).test_parity(0x44) { ft.fsubr_m(c18).fdiv_m(c18) } else { zero };
        let w = ease(u);
        let wx = w.fmul_m(tf(0x8C0));
        setf(0x50, w.fmul_m(tf(0x8C4)).to_f32());
        setf(0x54, w.fmul_m(tf(0x8C8)).to_f32());
        set(0x10, wx.fadd_m(tf(0x89C)));
        set(0x14, x(f(0x50)).fadd_m(tf(0x8A0)));
        set(0x18, x(f(0x54)).fadd_m(tf(0x8A4)));
        copy3(p(0x4C), p(0x10));
        copy3(this.target_when_inter_pol().ptr(), p(0x10));
    } else if !ft.fcom(x(c18)).test_any(0x41) {
        let c1c = tf(0xC1C);
        let u = if x(c1c).fcom(zero).test_parity(0x44) { ft.fsub_m(c18).fdiv_m(c1c) } else { x(K_1.get()) };
        setf(0x20, ease(u).to_f32());
        if !x(tf(0xC18)).fcom(zero).test_parity(0x44) {
            copy3(this.target_when_inter_pol().into(), this.starting_target_for_inter_pol().into());
        }
        let cam = active_cam(this);
        let dx = x(cam.target_coors_for_fudge_inter().x().read()).fsub_m(tf(0x8E4));
        let dy = x(cam.target_coors_for_fudge_inter().y().read()).fsub_m(tf(0x8E8));
        set(0x18, x(cam.target_coors_for_fudge_inter().z().read()).fsub_m(tf(0x8EC)));
        let w = f(0x20);
        setf(0x4C, dx.fmul_m(w).to_f32());
        let py = dy.fmul_m(w);
        let pz = x(f(0x18)).fmul_m(w);
        set(0x10, x(f(0x4C)).fadd_m(tf(0x8E4)));
        set(0x14, py.fadd_m(tf(0x8E8)));
        set(0x18, pz.fadd_m(tf(0x8EC)));
        copy3(p(0x4C), p(0x10));
    }
    // Source / up / FOV.
    let fs = f(0x1C);
    let c10 = tf(0xC10);
    let looking_at_player = || this.looking_at_player().read_raw();
    if !x(fs).fcom(x(c10)).test_parity(0x41) {
        // fS <= C10 (0x52BCEE).
        let u = if x(c10).fcom(zero).test_parity(0x44) { x(c10).fsub_m(fs).fdiv_m(c10) } else { zero };
        let w = ease(u);
        setf(0x1C, w.to_f32());
        let wx = w.fmul_m(tf(0x8B4));
        let wy = x(f(0x1C)).fmul_m(tf(0x8B8));
        setf(0x74, x(f(0x1C)).fmul_m(tf(0x8BC)).to_f32());
        this.source_when_inter_pol().x().write(wx.fadd_m(tf(0x890)).to_f32());
        this.source_when_inter_pol().y().write(wy.fadd_m(tf(0x894)).to_f32());
        this.source_when_inter_pol().z().write(x(f(0x74)).fadd_m(tf(0x898)).to_f32());
        if looking_at_player() != 0 {
            push_out(b, this.source_when_inter_pol().ptr(), false);
        }
        let w = f(0x1C);
        let ux = x(w).fmul_m(tf(0x8CC));
        let uy = x(w).fmul_m(tf(0x8D0));
        setf(0x74, x(w).fmul_m(tf(0x8D4)).to_f32());
        this.up_when_inter_pol().x().write(ux.fadd_m(tf(0x8A8)).to_f32());
        this.up_when_inter_pol().y().write(uy.fadd_m(tf(0x8AC)).to_f32());
        this.up_when_inter_pol().z().write(x(f(0x74)).fadd_m(tf(0x8B0)).to_f32());
        this.fov_when_inter_pol().write(x(w).fmul_m(tf(0x114)).fadd_m(tf(0x170)).to_f32());
        copy3(p(0x30), this.source_when_inter_pol().ptr());
        for i in 0..3 {
            set(0x3C + i * 4, x(f(0x4C + i * 4)).fsub_m(f(0x30 + i * 4)));
        }
        this.store_values_during_inter_pol(p(0x30), this.target_when_inter_pol().into(), this.up_when_inter_pol().into(), this.fov_when_inter_pol().ptr());
        normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
        if looking_at_player() == 1 {
            setf(0x24, 0.0);
            setf(0x28, 0.0);
            setf(0x2C, 1.0);
        } else {
            copy3(p(0x24), this.up_when_inter_pol().ptr());
        }
        normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
        orthonormalise(this.ptr(), b);
        wr::<u32>(b, 0x58, this.fov_when_inter_pol().read().to_bits());
    } else if !x(fs).fcom(x(c10)).test_any(0x41) && !x(fs).fcom(x(K_1.get())).test_parity(0x41) {
        // C10 < fS <= 1 (0x52C040).
        let c14 = tf(0xC14);
        let u = if x(c14).fcom(zero).test_parity(0x44) { x(fs).fsub_m(c10).fdiv_m(c14) } else { x(K_1.get()) };
        setf(0x1C, ease(u).to_f32());
        let w = rd::<u32>(b, 0x1C);
        let swi = this.source_when_inter_pol();
        let cam = active_cam(this);
        vector_sub(p(0x6C), cam.source().into(), swi.into());
        vector_scale(p(0x10), p(0x6C), f32::from_bits(w));
        vector_add(p(0x70), swi.ptr(), p(0x10));
        copy3(p(0x30), p(0x70));
        if looking_at_player() != 0 {
            push_out(b, p(0x30), true);
        }
        let fovwi = tf(0x110);
        let cam = active_cam(this);
        setf(0x58, x(cam.fov().read()).fsub_m(fovwi).fmul_m(f(0x1C)).fadd_m(fovwi).to_f32());
        let uwi = this.up_when_inter_pol();
        vector_sub(p(0x74), cam.up().into(), uwi.into());
        vector_scale(p(0x6C), p(0x74), f32::from_bits(w));
        vector_add(p(0x10), uwi.ptr(), p(0x6C));
        let fxv = x(f(0x4C)).fsub_m(f(0x30));
        copy3(p(0x24), p(0x10));
        set(0x3C, fxv);
        set(0x40, x(f(0x50)).fsub_m(f(0x34)));
        set(0x44, x(f(0x54)).fsub_m(f(0x38)));
        this.store_values_during_inter_pol(p(0x30), p(0x4C), p(0x24), p(0x58));
        normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
        if looking_at_player() == 1 {
            setf(0x24, 0.0);
            setf(0x28, 0.0);
            setf(0x2C, 1.0);
        }
        orthonormalise(this.ptr(), b);
        wr::<u32>(b, 0x58, this.fov_when_inter_pol().read().to_bits());
    }
    // 0x52C340.
    for i in 0..3 {
        set(0x10 + i * 4, x(f(0x30 + i * 4)).fsub_m(f(0x4C + i * 4)));
    }
    let h = x(f(0x14)).fmul_m(f(0x14)).fadd(x(f(0x10)).fmul_m(f(0x10))).fsqrt().to_f32();
    let alpha = X87::from_f64_exact(get_atan_of_xy(f32::from_bits(h.to_bits()), f32::from_bits(rd(b, 0x18)))).to_f32();
    let beta = X87::from_f64_exact(get_atan_of_xy(f32::from_bits(rd(b, 0x10)), f32::from_bits(rd(b, 0x14)))).to_f32();
    setf(0x1C, alpha);
    setf(0x20, beta);
    active_cam(this).keep_track_of_the_speed(p(0x30), p(0x4C), p(0x24), GPtr::<u8>::cast::<f32>(p(0x1C)), GPtr::<u8>::cast::<f32>(p(0x20)), GPtr::<u8>::cast::<f32>(p(0x58)));
}

/// The 1.3 push-out of a source `s` (x, y) from the target (`B+0x4C`) while interpolating: `dx`, `dy` as
/// f32 at `B+0x10` / `B+0x14`; when `sqrt(dx*dx + dy*dy) < 1.3`, `a = GetATanOfXY(dx, dy)` and
/// `s.x = cos(a) * 1.3 + tgt.x`, `s.y = sin(a) * 1.3 + tgt.y`. `dy_first`: the second branch forms
/// `dy*dy` first (the sum is the same).
fn push_out(b: GPtr<u8>, s: GPtr<u8>, dy_first: bool) {
    let f = |o: isize| rd::<f32>(b, o);
    wr::<f32>(b, 0x10, x(rd(s, 0)).fsub_m(f(0x4C)).to_f32());
    wr::<f32>(b, 0x14, x(rd(s, 4)).fsub_m(f(0x50)).to_f32());
    let xx = x(f(0x10)).fmul_m(f(0x10));
    let yy = x(f(0x14)).fmul_m(f(0x14));
    let sum = if dy_first { yy.fadd(xx) } else { xx.fadd(yy) };
    if sum.fsqrt().fcom(x(k(K_MIN_DIST))).test_parity(0x05) {
        return;
    }
    let a = X87::from_f64_exact(get_atan_of_xy(f32::from_bits(rd(b, 0x10)), f32::from_bits(rd(b, 0x14))));
    wr::<f32>(s, 0, a.fcos().fmul_m(k(K_MIN_DIST)).fadd_m(f(0x4C)).to_f32());
    wr::<f32>(s, 4, a.fsin().fmul_m(k(K_MIN_DIST)).fadd_m(f(0x50)).to_f32());
}

/// Both interpolation branches' end (0x52BF32 / 0x52C258): modes 1 and 37 take
/// `up = Normalise(front x (-1, 0, 0))`, the others `r = Normalise(front x up)`, `up = Normalise(r x front)`.
fn orthonormalise(this: GPtr<u8>, b: GPtr<u8>) {
    let p = |o: isize| b.byte_add(o);
    let mode = active_cam(Camera::from(this)).mode().read();
    normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x3C)));
    if mode == 1 || mode == 0x25 {
        wr::<f32>(b, 0x5C, -1.0);
        wr::<f32>(b, 0x60, 0.0);
        wr::<f32>(b, 0x64, 0.0);
        cross_product(p(0x78), p(0x3C), p(0x5C));
    } else {
        normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
        cross_product(p(0x6C), p(0x3C), p(0x24));
        for i in 0..3 {
            wr::<u32>(b, 0x5C + i * 4, rd::<u32>(b, 0x6C + i * 4));
        }
        normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x5C)));
        cross_product(p(0x78), p(0x5C), p(0x3C));
    }
    for i in 0..3 {
        wr::<u32>(b, 0x24 + i * 4, rd::<u32>(b, 0x78 + i * 4));
    }
    normalise(GPtr::<u8>::cast::<[f32;3]>(p(0x24)));
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_CAMERA_PROCESS];
