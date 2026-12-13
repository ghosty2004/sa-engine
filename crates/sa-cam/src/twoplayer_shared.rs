//! `CCam::Process_Cam_TwoPlayer` (0x525E50): the shared two-player camera that keeps both players on
//! foot (or both in their own vehicles) in view, or follows the one player in focus.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::rdata;
use sa_core::hook;
use sa_core::mem::GPtr;

use crate::common::{Fpu, g, k, rd, wr};
use crate::followped::{ci_pow, fpatan};
use sa_world::world::garage_update::now;
use crate::camfx::CUR_CAM_COL_VARS;
use crate::twoplayer::{PLAYER0_PED, PLAYER1_PED, pos_of, process_line_of_sight, vector_normalise};
use crate::views::Cam;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::camera::TWO_PLAYER_PED_IN_FOCUS;
use crate::data::{BETA_SPEED_DECAY, BETA_SPEED_LIMIT, DRIFT_LIMIT, DRIFT_RATE, LAST_TIME2_PLAYER_CAMERA_COLLIDED, LAST_TIME2_PLAYER_CAMERA_WAS_OK};
use crate::followcar::CAR_STICK_SCALE;
use sa_world::world::gamelogic::{PRINT_FOCUS_HELP_COUNTER, PRINT_FOCUS_HELP_TIMER};
use sa_core::timer::TIME_STEP;
use sa_core::shared_globals::THE_TEXT;

sa_core::orig! {
    /// `FUN_00513220(CVector point)` (0x513220, the vector by value; ECX is never read)
    fn two_player_point_sees_both(x: u32, y: u32, z: u32) -> u8 = stdcall 0x513220 => crate::twoplayer::two_player_point_sees_both;
}
/// "WRN2_2P" in `.rdata`.
const KEY_WRN2_2P: usize = 0x859884;

const K_0_15: Global<f32> = sa_core::rdata::THREE_TWENTIETHS;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MINUS_PI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_0_2: Global<f32> = crate::data::ONE_FIFTH_862F58;
const K_0_1: u32 = 0x3DCC_CCCD;
const K_0_01: Global<f32> = sa_core::rdata::ONE_HUNDREDTH;
const K_ONE: u32 = 0x3F80_0000;
const K_128: Global<f32> = sa_core::rdata::ONE_HUNDRED_TWENTY_EIGHT;
const K_MINUS_128: Global<f32> = sa_core::rdata::MINUS_ONE_HUNDRED_TWENTY_EIGHT;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_1_OVER_14: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const ALPHA_SHARED: u32 = 0xBF06_0A92;
const FOV_SHARED: u32 = 0x428C_0000;

/// One player in focus: his vehicle through `Process_FollowCar_SA` (the target entity switched to it for
/// the call, then player 0's ped), else his ped through `Process_FollowPed_SA` (player 1's ped as the
/// target for that call only when he is the one in focus).
fn follow_one_player(this: GPtr<u8>, ped_cell: usize) {
    let cam = Cam::from(this);
    use sa_world::bindings::{cam_follow_car_sa, cam_follow_ped_sa};
    let ped = Ped::from(g::<GPtr<u8>>(ped_cell).read());
    let veh = ped.vehicle().get();
    if ped.ped_flags().read().bits() & 0x100 != 0 && !veh.is_null() {
        wr(this, 0x21C, veh);
        cam_follow_car_sa(this, pos_of(veh.ptr()), 0, 0, 0, 0);
        wr(this, 0x21C, g::<GPtr<u8>>(PLAYER0_PED).read());
    } else if ped_cell == PLAYER1_PED {
        wr(this, 0x21C, ped);
        cam_follow_ped_sa(this, pos_of(g::<GPtr<u8>>(PLAYER1_PED).read()), 0, 0, 0, 0);
        wr(this, 0x21C, g::<GPtr<u8>>(PLAYER0_PED).read());
    } else {
        cam_follow_ped_sa(this, pos_of(ped.ptr()), 0, 0, 0, 0);
    }
    cam.reset_statics().write_raw(0);
}

/// Candidate source / front for `heading` into the frame's locals, and whether both players are visible
/// from that source.
fn try_heading(this: GPtr<u8>, heading: f32, src: &mut [u32; 3], front: &mut [u32; 3]) -> bool {
    let sp = GPtr::<u32>::from_raw(src.as_mut_ptr()).cast::<u8>();
    let fp = GPtr::<u32>::from_raw(front.as_mut_ptr()).cast::<u8>();
    Cam::from(this).two_player_vectors(heading.to_bits(), sp, fp, this.byte_add(0x148));
    two_player_point_sees_both(src[0], src[1], src[2]) != 0
}

/// After a blocked correction: the beta speed (+0xC0) is zeroed when it has the correction's sign.
fn stop_turning_into_the_wall(this: GPtr<u8>, t: f32) {
    let cam = Cam::from(this);
    let mut f = Fpu::new();
    let bs = || cam.beta_speed().read();
    f.fld(t);
    f.fcomp_m(0.0);
    let reset = if !f.jne(0x41) {
        f.fld(bs());
        f.fcomp_m(0.0);
        !f.jne(0x41) || {
            f.fld(t);
            f.fcomp_m(0.0);
            !f.jp(5) && {
                f.fld(bs());
                f.fcomp_m(0.0);
                !f.jp(5)
            }
        }
    } else {
        f.fld(t);
        f.fcomp_m(0.0);
        !f.jp(5) && {
            f.fld(bs());
            f.fcomp_m(0.0);
            !f.jp(5)
        }
    };
    if reset {
        cam.beta_speed().write(0.0);
    }
    LAST_TIME2_PLAYER_CAMERA_COLLIDED.set(now());
}

/// `cand += 0.15` when `t > 0.01`, `cand -= 0.15` when `t < 0.01`; then, when `|t| > 0.01`, the
/// candidate is tried and a blocked one zeroes `t`.
fn nudge_candidate(this: GPtr<u8>, cand: &mut f32, t: &mut f32, src: &mut [u32; 3], front: &mut [u32; 3]) {
    let mut f = Fpu::new();
    f.fld(*t);
    f.fcomp_m(K_0_01.get());
    if !f.jne(0x41) {
        f.fld(*cand);
        f.fadd_m(K_0_15.get());
        *cand = f.fstp();
    } else {
        f.fld(*t);
        f.fcomp_m(K_0_01.get());
        if !f.jp(5) {
            f.fld(*cand);
            f.fsub_m(K_0_15.get());
            *cand = f.fstp();
        }
    }
    f.fld(*t);
    f.fabs();
    f.fcomp_m(K_0_01.get());
    if f.jne(0x41) {
        return;
    }
    if !try_heading(this, *cand, src, front) {
        stop_turning_into_the_wall(this, *t);
        *t = 0.0;
    }
}

/// `v` wrapped into `(ref - pi, ref + pi]` by one 2 pi step, on the x87 stack.
fn wrap_around(f: &mut Fpu, reference: f32) {
    f.fld(reference);
    f.fadd_m(K_PI.get());
    f.fld_st(1);
    f.fcompp();
    if !f.jne(0x41) {
        f.fsub_m(K_2PI.get());
        return;
    }
    f.fld(reference);
    f.fsub_m(K_PI.get());
    f.fld_st(1);
    f.fcompp();
    if !f.jp(5) {
        f.fadd_m(K_2PI.get());
    }
}

/// `x` clamped to `[-lim, lim]` on the x87 stack (`-lim` rounded through the `newB` slot).
fn clamp_by(f: &mut Fpu, lim: f32, slot: &mut f32) {
    f.fcom_m(lim);
    if !f.jne(0x41) {
        f.pop();
        f.fld(lim);
        return;
    }
    f.fld(lim);
    f.fchs();
    *slot = f.fstp();
    f.fcom_m(*slot);
    if !f.jp(5) {
        f.pop();
        f.fld(*slot);
    }
}

#[hook]
impl Cam {
    /// Thiscall, no arguments. Either player's focus button (pad 0: 0 <-> 2, pad 1: 1 <-> 2) picks the
    /// player in focus; one player in focus is followed alone. Both: alpha -30 degrees; up to 21 headings
    /// around beta (beta -/+ k * 0.15) are tried until both players are visible from the candidate source
    /// (the times of the last success / collision recorded). The target heading moves at most 0.1 per
    /// frame; with no collision for a second it drifts by the players' summed velocity heading and by both
    /// players' aim sticks, each nudge tried and dropped when it blocks (the beta speed zeroed when it
    /// turns the same way). beta speed = clamped rate blended with `0.8^ts`; beta += ts * beta speed; the
    /// camera vectors come from 0x5132D0. With no heading clear for 500 ms the source is pulled in to the
    /// first hit and "WRN2_2P" is shown (at most 6 times, a minute apart). FOV 70, up from front.
    #[hook(addr = 0x525E50, conv = thiscall, name = "CCam::Process_Cam_TwoPlayer", this = "CCam",
           expect = "83 EC 74 53 55 56 57 33 DB",
           route = "L2", hazards = "x87-transcendental",
           note = "FPATAN of the summed velocity, _CIpow of the time step")]
    pub fn process_cam_two_player(self) {
        use crate::camcontrol::pad_cycle_camera_down;
        use sa_core::bindings::{cross_product, get_pad, hud_set_help_message, text_get, vector_magnitude};
        use sa_world::bindings::aim_weapon_left_right;

        let focus = TWO_PLAYER_PED_IN_FOCUS.ptr();
        if pad_cycle_camera_down(get_pad(0)) != 0 {
            focus.write(if focus.read() != 0 { 0 } else { 2 });
        } else if pad_cycle_camera_down(get_pad(1)) != 0 {
            focus.write(if focus.read() == 1 { 2 } else { 1 });
        }
        match focus.read() {
            0 => return follow_one_player(self.ptr(), PLAYER0_PED),
            1 => return follow_one_player(self.ptr(), PLAYER1_PED),
            _ => {}
        }

        let ts = || TIME_STEP.get();
        let beta = || self.horizontal_angle().read();
        let mut src = [0u32; 3];
        let mut front = [0u32; 3];
        let mut f = Fpu::new();

        self.vertical_angle().write(f32::from_bits(ALPHA_SHARED));
        self.alpha_speed().write(0.0);
        let mut cand = 0f32;
        let mut i = 0i32;
        while i < 21 {
            let step = (i + 1) / 2;
            f.fild(step);
            f.fmul_m(K_0_15.get());
            if i & 1 != 0 {
                f.fadd_m(beta());
            } else {
                f.fsubr_m(beta());
            }
            cand = f.fstp();
            if try_heading(self.ptr(), cand, &mut src, &mut front) {
                LAST_TIME2_PLAYER_CAMERA_WAS_OK.set(now());
                break;
            }
            i += 1;
        }
        let clear = i == 0;
        if i == 21 {
            cand = beta();
        }
        if i > 0 {
            LAST_TIME2_PLAYER_CAMERA_COLLIDED.set(now());
        }
        if self.reset_statics().read() {
            self.horizontal_angle().write(cand);
        }

        f.fld(cand);
        f.fld(beta());
        f.fadd_m(K_PI.get());
        f.fcomp_m(cand);
        if !f.jp(5) {
            f.pop();
            f.fld(cand);
            f.fsub_m(K_2PI.get());
        } else {
            f.fld(beta());
            f.fsub_m(K_PI.get());
            f.fcomp_m(cand);
            if !f.jne(0x41) {
                f.pop();
                f.fld(cand);
                f.fadd_m(K_2PI.get());
            }
        }
        f.fsub_m(beta());
        f.fmul_m(K_0_2.get());
        let mut slot = 0f32;
        clamp_by(&mut f, k(K_0_1), &mut slot);
        f.fadd_m(beta());
        let mut t = 0f32;
        let new_beta = f.fstp();

        let settled = || clear && now() >= LAST_TIME2_PLAYER_CAMERA_COLLIDED.get().wrapping_add(1000);
        if settled() {
            let p0 = g::<GPtr<u8>>(PLAYER0_PED).read();
            let p1 = g::<GPtr<u8>>(PLAYER1_PED).read();
            let mut v = [0f32; 3];
            for (j, c) in v.iter_mut().enumerate() {
                let o = 0x44 + 4 * j as isize;
                f.fld(rd::<f32>(p0, o));
                f.fadd_m(rd::<f32>(p1, o));
                *c = if j < 2 { f.fstp() } else { f.fst() };
            }
            f.fmul_m(v[2]);
            f.fld(v[0]);
            f.fmul_m(v[0]);
            f.faddp(1);
            f.fld(v[1]);
            f.fmul_m(v[1]);
            f.faddp(1);
            f.fcom_m(K_0_01.get());
            if f.jne(0x41) {
                f.pop();
                f.fld(cand);
                f.fsub_m(K_0_15.get());
                cand = f.fstp();
            } else {
                f.fld(DRIFT_RATE.get());
                f.fmul_m(ts());
                let rate = f.fstp();
                f.fld(DRIFT_LIMIT.get());
                f.fmul_m(ts());
                let lim = f.fstp();
                f.fld(v[0]);
                f.fchs();
                f.fld(v[1]);
                fpatan(&mut f);
                f.fsub_m(K_HALF_PI.get());
                let mut h = f.fst();
                f.fsub_m(new_beta);
                f.fcom_m(K_PI.get());
                if !f.jne(0x41) {
                    f.pop();
                    f.fld(h);
                    f.fsub_m(K_2PI.get());
                    h = f.fstp();
                } else {
                    f.fcomp_m(K_MINUS_PI.get());
                    if !f.jp(5) {
                        f.fld(h);
                        f.fadd_m(K_2PI.get());
                        h = f.fstp();
                    }
                }
                f.fsqrt();
                f.fmul_m(rate);
                f.fcomp_m(rdata::ONE.get());
                if !f.jne(0x41) {
                    f.fld(rdata::ONE.get());
                } else {
                    let vp = GPtr::<f32>::from_raw(v.as_mut_ptr()).cast::<u32>();
                    f.push(sa_math::fpu::st0(vector_magnitude(vp)));
                    f.fmul_m(rate);
                }
                f.fld(h);
                f.fsub_m(new_beta);
                f.fmul_st(1);
                t = f.fstp();
                f.pop();
                f.fld(t);
                f.fcomp_m(lim);
                if !f.jne(0x41) {
                    t = lim;
                } else {
                    f.fld(lim);
                    f.fchs();
                    f.fld(t);
                    f.fcomp_st(1);
                    if f.jp(5) {
                        f.pop();
                    } else {
                        t = f.fstp();
                    }
                }
                nudge_candidate(self.ptr(), &mut cand, &mut t, &mut src, &mut front);
            }
        }

        f.fld(t);
        f.fadd_m(new_beta);
        wrap_around(&mut f, beta());
        f.fld(rdata::ONE.get());
        f.fcomp_m(ts());
        if f.jne(0x41) {
            f.fld(ts());
        } else {
            f.fld(rdata::ONE.get());
        }
        f.fxch(1);
        f.fsub_m(beta());
        f.fdiv_st(1);
        let rate = f.fstp();
        f.pop();
        f.fld(BETA_SPEED_DECAY.get());
        f.fld(ts());
        ci_pow(&mut f);
        let lim = BETA_SPEED_LIMIT.get();
        let p = f.fstp();

        let mut slot = rate;
        if settled() {
            let a0 = -i32::from(aim_weapon_left_right(get_pad(0), g::<GPtr<u8>>(PLAYER0_PED).read()));
            let p1 = g::<GPtr<u8>>(PLAYER1_PED).read();
            f.fild(a0);
            let a0 = f.fstp();
            let a1 = i32::from(aim_weapon_left_right(get_pad(1), p1));
            f.fild(a1);
            f.fsubr_m(a0);
            f.fcom_m(K_128.get());
            if !f.jne(0x41) {
                f.pop();
                f.fld(K_128.get());
            } else {
                f.fcom_m(K_MINUS_128.get());
                if !f.jp(5) {
                    f.pop();
                    f.fld(K_MINUS_128.get());
                }
            }
            f.fld_st(0);
            f.fabs();
            f.fld(self.fov().read());
            f.fmul_m(K_0_0125.get());
            f.fmul_m(K_1_OVER_14.get());
            f.fmulp(1);
            f.fmul_m(CAR_STICK_SCALE.get());
            f.fmul_m(CAR_STICK_SCALE.get());
            f.fmul_st(1);
            t = f.fstp();
            f.pop();
            nudge_candidate(self.ptr(), &mut cand, &mut t, &mut src, &mut front);
            f.fld(t);
            f.fadd_m(rate);
        } else {
            f.fld(rate);
        }
        clamp_by(&mut f, lim, &mut slot);

        f.fld(rdata::ONE.get());
        f.fsub_m(p);
        f.fmulp(1);
        f.fld(p);
        f.fmul_m(self.beta_speed().read());
        f.faddp(1);
        self.beta_speed().write(f.fst());
        f.fmul_m(ts());
        f.fadd_m(beta());
        let b = f.fstp();
        self.horizontal_angle().write(b);
        self.two_player_vectors(b.to_bits(), self.source().into(), self.front().into(), self.target_coors_for_fudge_inter().into());

        if i == 21 && now().wrapping_sub(LAST_TIME2_PLAYER_CAMERA_WAS_OK.get()) > 500 {
            let mut hit = GPtr::<u8>::NULL;
            let mut cp = [0u32; 11];
            CUR_CAM_COL_VARS.set(5);
            let source = self.source();
            if process_line_of_sight(
                self.target_coors_for_fudge_inter().into(),
                source.into(),
                GPtr::<u32>::from_raw(cp.as_mut_ptr()).cast::<u8>(),
                GPtr::<GPtr<u8>>::from_raw(&mut hit).cast::<u8>(),
                1, 0, 0, 0, 0, 1, 1, 0,
            ) != 0
            {
                for (j, w) in cp[..3].iter().enumerate() {
                    wr::<u32>(source.ptr(), 4 * j as isize, *w);
                }
            }
            if now() > PRINT_FOCUS_HELP_TIMER.get() && PRINT_FOCUS_HELP_COUNTER.get() < 6 {
                let text = text_get(THE_TEXT.ptr().cast(), GPtr::from_addr(KEY_WRN2_2P));
                hud_set_help_message(text, 0, 0, 0);
                PRINT_FOCUS_HELP_TIMER.set(now().wrapping_add(60_000));
                let c = PRINT_FOCUS_HELP_COUNTER.ptr();
                c.write(c.read().wrapping_add(1));
            }
        }

        let up = self.up();
        let front = self.front();
        up.x().write(0.0);
        up.y().write(0.0);
        up.z().write(f32::from_bits(K_ONE));
        vector_normalise(up.ptr().cast());
        let mut right = [0u32; 3];
        let rp = GPtr::<u32>::from_raw(right.as_mut_ptr()).cast::<u8>();
        cross_product(rp, up.into(), front.into());
        vector_normalise(rp.cast());
        let mut tmp = [0u32; 3];
        let r = cross_product(GPtr::<u32>::from_raw(tmp.as_mut_ptr()).cast::<u8>(), front.ptr(), rp);
        for j in 0..3 {
            wr::<u32>(up.ptr(), 4 * j, rd::<u32>(r, 4 * j));
        }
        vector_normalise(up.ptr().cast());
        self.fov().write(f32::from_bits(FOV_SHARED));
        self.reset_statics().write(false);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_CAM_TWO_PLAYER];
