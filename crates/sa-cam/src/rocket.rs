//! PORT-CAM-3 (helper A): `CCam::Process_Rocket` (0x511B50), the rocket-launcher first-person camera
//! (modes 8 and 51, heat seeking). Ported from the 1.0 US bytes (gta-reversed reverses it; reading aid
//! only, the bytes win). Same technique as [`crate::followped`]: a frame array at the original's
//! `B`-relative offsets (B = ESP after the four register pushes) and the [`Fpu`] machine.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::platform::SCENE_CAMERA;
use sa_core::{hook, orig};

use crate::camcol::set_near_clip_raw;
use crate::cammodes::ped_get_bone_position;
use crate::camproc::{find_player_ped, get_atan_of_xy_bits, get_pad};
use crate::common::{Fpu, g, rd, wr};
use crate::followped::{copy3, d, entity_pos, fcos, fsin, push_st0};
use crate::views::Cam;
use sa_core::views::{Entity, EntityFlags, Vector};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::data::{BYTE_B70000, DWORD_B6_FFF8, DWORD_B6_FFFC, ROCKET_NEAR_CLIP};
use sa_core::timer::TIME_MS;
use sa_input::pad::USE_MOUSE_3RD_PERSON;

pub use sa_core::bindings::entity_update_rp_hanim as entity_update_rp_h_anim;
pub use sa_world::bindings::entity_update_rw_frame;
pub use sa_core::bindings::matrix_update_rw_matrix;
pub use sa_world::bindings::simple_transform_update_rw_matrix;
pub use sa_core::bindings::world_get_is_line_of_sight_clear as get_is_line_of_sight_clear;
pub use sa_world::bindings::weapon_effects_mark_target;
pub use sa_world::bindings::pick_target_for_heat_seeking_missile;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;
use crate::data::MOUSE_ACCEL_VERTICAL;
orig! {
    /// `CPad::LookAroundLeftRight(CPed*)` / `LookAroundUpDown(CPed*)` (0x540BD0 / 0x540CC0, AX)
    pub fn pad_look_around_left_right(pad: GPtr<u8>, ped: GPtr<u8>) -> i16 = thiscall 0x540BD0 => unported;
    pub fn pad_look_around_up_down(pad: GPtr<u8>, ped: GPtr<u8>) -> i16 = thiscall 0x540CC0 => unported;
}
const MOUSE_X: usize = 0xB73424;
const MOUSE_Y: usize = 0xB73428;
const TIME_STEP: usize = 0xB7CB5C;
const CAMERA_TARGET: usize = 0xB6F980;
/// `CWeaponEffects` cross-hair 0 fields written here (0xC8A83C, colour bytes 0xC8A84C..4E, 0xC8A85C).
const XHAIR_0: usize = 0xC8A83C;
const XHAIR_R: usize = 0xC8A84C;
const XHAIR_G: usize = 0xC8A84D;
const XHAIR_B: usize = 0xC8A84E;
const XHAIR_SIZE: usize = 0xC8A85C;

const K_1: Global<f32> = sa_core::rdata::ONE;
const K_0: Global<f32> = sa_core::rdata::ZERO;
const K_M1: Global<f32> = sa_core::rdata::MINUS_ONE;
const K_0_1: Global<f32> = sa_core::rdata::ONE_TENTH;
const K_4: Global<f32> = sa_core::rdata::FOUR;
const K_0_0001: Global<f32> = sa_core::rdata::ONE_OVER_10000;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_M3: Global<f32> = sa_core::rdata::MINUS_THREE;
const K_1_14: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_ALPHA_MIN: Global<f32> = crate::data::F32_BFC7F1E7;
const K_ALPHA_MAX: Global<f32> = crate::data::THIRD_PI;
const K_UD_SCALE: Global<f32> = crate::data::ONE_TWENTY_TWO_THOUSAND_FIVE_HUNDREDTH;
const K_LR_SCALE: Global<f32> = crate::data::F32_3D6A0EA1;
#[hook]
impl Cam {
    /// Thiscall, `ret 0x14`. Order of calls, re-reads and x87 operations as in the bytes:
    /// - a non-ped target only sets the near clip ([0x8CCC9C]);
    /// - FOV 70; reset: beta2 (+0xA8) = beta with the mouse and no aimed-at entity, else alpha 0, beta =
    ///   beta2 = heading - pi/2; the three statics zeroed, collision checks on;
    /// - the ped's RW matrix / frame / animation updated, source = bone 5 + (0, 0, 0.1);
    /// - mouse (x or y non-zero): `dB = (mx * -3) * (FOV*0.0125 * accelH)`, `dA = (FOV*0.0125 * accelV) *
    ///   (my * 4)`; pad: `dB = sign(LR) * (((LR*LR) * 0.0001) * ((FOV*0.0125) * 0.0571)) * ts`, `dA =
    ///   (((UD*UD) * 4.44e-5) * ((FOV*0.0125) * 1/14)) * ts * sign(UD)` (look-around stick); beta += dB,
    ///   alpha += dA, `ClipBeta`, alpha clamped to [-1.5620697, 1.0471976];
    /// - front from alpha / beta, `GetVectorsReadyForRW`; the target entity's rotations = `atan(front) -
    ///   pi/2`;
    /// - heat seeking: `PickTargetForHeatSeekingMissile(source, front, 1.2, player, false, last)`; the lock
    ///   bit (CPlayerData+0xA0 bit 31) is refreshed by a line-of-sight test (ped and target collision bits
    ///   cleared around it) when `now - (low31 == 0) > 1000`, the low 31 bits then become `1 < now`; the
    ///   lock time +0x94, `MarkTarget`, the cross-hair colour (green after 1.5 s locked) and +0x98 =
    ///   target.
    #[hook(addr = 0x511B50, conv = thiscall, name = "CCam::Process_Rocket", expect = "83 EC 28 53 55 56 8B F1", this = "CCam")]
    pub fn process_rocket(self, _target: GPtr<u8>, _o: u32, _sv: u32, _svw: u32, heat_seeking: u32) {
        let mut fr = [0u32; 0x14];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        wr::<u32>(b, 0x4C, heat_seeking);
        let mut fpu = Fpu::new();
        let f = &mut fpu;
        let t = self.cam_target_entity().get();
        if rd::<u8>(t.ptr(), 0x36) & 7 != 3 {
            set_near_clip_raw(SCENE_CAMERA.get(), f32::from_bits(ROCKET_NEAR_CLIP.get()));
            return;
        }
        self.fov().write(f32::from_bits(0x428C_0000));
        if self.reset_statics().read() {
            if USE_MOUSE_3RD_PERSON.get() != 0 && rd::<GPtr<u8>>(t.ptr(), 0x71C).is_null() {
                self.initial_player_orientation().write(self.horizontal_angle().read());
            } else {
                f.fld(rd(t.ptr(), 0x558));
                self.vertical_angle().write(0.0);
                f.fsub_m(K_HALF_PI.get());
                self.horizontal_angle().write(f.fstp());
                self.initial_player_orientation().write(self.horizontal_angle().read());
            }
            self.reset_statics().write(false);
            BYTE_B70000.set(0);
            DWORD_B6_FFFC.set(0);
            DWORD_B6_FFF8.set(0);
            self.collision_checks_on().write(true);
        }
        let rw = t.rw_object().read();
        if !rw.is_null() {
            let rwm = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
            let m = t.matrix().get();
            if !m.is_null() {
                matrix_update_rw_matrix(m.ptr(), rwm);
            } else {
                simple_transform_update_rw_matrix(t.placement().ptr(), rwm);
            }
        }
        entity_update_rw_frame(self.cam_target_entity().get().ptr().into());
        entity_update_rp_h_anim(self.cam_target_entity().get().ptr());
        ped_get_bone_position(self.cam_target_entity().get().ptr(), b.byte_add(0x2C), 5, 1);
        let src = self.source();
        wr(b, 0x28, src);
        copy3(src.ptr(), b.byte_add(0x2C));
        f.fld(self.source().z().read());
        f.fadd_m(K_0_1.get());
        self.source().z().write(f.fstp());
        let _ = get_pad(0);
        wr::<u32>(b, 0x1C, g::<u32>(MOUSE_X).read());
        f.fld(rd(b, 0x1C));
        f.fcomp_m(K_0.get());
        wr::<u32>(b, 0x20, g::<u32>(MOUSE_Y).read());
        let mouse = f.jp(0x44) || {
            f.fld(rd(b, 0x20));
            f.fcomp_m(K_0.get());
            f.jp(0x44)
        };
        if mouse {
            f.fld(rd(b, 0x1C));
            f.fmul_m(K_M3.get());
            f.fld(rd(b, 0x20));
            f.fmul_m(K_4.get());
            wr::<f32>(b, 0x10, f.fstp());
            f.fld(self.fov().read());
            f.fmul_m(K_0_0125.get());
            wr::<f32>(b, 0x14, f.fst());
            f.fmul_m(d(MOUSE_ACCEL_HORZNTL.ptr().addr()));
            f.fmulp(1);
            f.fld(rd(b, 0x14));
            f.fmul_m(d(MOUSE_ACCEL_VERTICAL.ptr().addr()));
            f.fmul_m(rd(b, 0x10));
        } else {
            let ped = self.cam_target_entity().get();
            let lr = i32::from(pad_look_around_left_right(get_pad(0), ped.ptr())).wrapping_neg();
            wr::<i32>(b, 0x1C, lr);
            let ped = self.cam_target_entity().get();
            f.fild(rd(b, 0x1C));
            wr::<f32>(b, 0x18, f.fstp());
            let ud = i32::from(pad_look_around_up_down(get_pad(0), ped.ptr()));
            wr::<i32>(b, 0x1C, ud);
            f.fild(rd(b, 0x1C));
            wr::<u32>(b, 0x1C, K_1.get().to_bits());
            wr::<f32>(b, 0x10, f.fstp());
            f.fld(K_1.get());
            f.fld(rd(b, 0x18));
            f.fcomp_m(K_0.get());
            if !f.jp(0x5) {
                f.fstp_st(0);
                f.fld(K_M1.get());
            }
            f.fld(rd(b, 0x10));
            f.fcomp_m(K_0.get());
            if !f.jp(0x5) {
                wr::<u32>(b, 0x1C, K_M1.get().to_bits());
            }
            f.fld(self.fov().read());
            f.fmul_m(K_0_0125.get());
            wr::<f32>(b, 0x14, f.fstp());
            f.fld(rd(b, 0x18));
            f.fmul_m(rd(b, 0x18));
            f.fmul_m(K_0_0001.get());
            f.fld(rd(b, 0x14));
            f.fmul_m(K_LR_SCALE.get());
            f.fmulp(1);
            f.fmul_m(d(TIME_STEP));
            f.fmulp(1);
            f.fld(rd(b, 0x10));
            f.fmul_m(rd(b, 0x10));
            f.fmul_m(K_UD_SCALE.get());
            f.fld(rd(b, 0x14));
            f.fmul_m(K_1_14.get());
            f.fmulp(1);
            f.fmul_m(d(TIME_STEP));
            f.fmul_m(rd(b, 0x1C));
        }
        // 0x511D94: [dA, dB] -> beta += dB, alpha += dA
        f.fxch(1);
        f.fadd_m(self.horizontal_angle().read());
        self.horizontal_angle().write(f.fstp());
        f.fadd_m(self.vertical_angle().read());
        self.vertical_angle().write(f.fstp());
        self.clip_beta();
        f.fld(self.vertical_angle().read());
        f.fcomp_m(K_ALPHA_MAX.get());
        if !f.jne(0x41) {
            self.vertical_angle().write(K_ALPHA_MAX.get());
        } else {
            f.fld(self.vertical_angle().read());
            f.fcomp_m(K_ALPHA_MIN.get());
            if !f.jp(0x5) {
                self.vertical_angle().write(K_ALPHA_MIN.get());
            }
        }
        // 0x511E31: front from alpha / beta
        let front = self.front();
        f.fld(self.vertical_angle().read());
        fcos(f);
        f.fld(self.horizontal_angle().read());
        fcos(f);
        f.fmul_st(1);
        f.fchs();
        wr::<f32>(b, 0x1C, f.fstp());
        front.x().write(f32::from_bits(rd::<u32>(b, 0x1C)));
        f.fld(self.horizontal_angle().read());
        fsin(f);
        f.fmul_st(1);
        f.fchs();
        wr::<f32>(b, 0x20, f.fstp());
        front.y().write(f32::from_bits(rd::<u32>(b, 0x20)));
        f.fstp_st(0);
        f.fld(self.vertical_angle().read());
        fsin(f);
        wr::<f32>(b, 0x24, f.fstp());
        front.z().write(f32::from_bits(rd::<u32>(b, 0x24)));
        self.get_vectors_ready_for_rw();
        push_st0(
            f,
            get_atan_of_xy_bits(front.x().read(), self.front().y().read()),
        );
        f.fsub_m(K_HALF_PI.get());
        let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
        let hs = rd::<u8>(b, 0x4C);
        f.fld_st(0);
        wr::<f32>(te, 0x558, f.fstp());
        let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
        wr::<f32>(te, 0x55C, f.fstp());
        if hs != 0 {
            heat_seeking_lock(b, front.ptr());
        }
        set_near_clip_raw(SCENE_CAMERA.get(), f32::from_bits(ROCKET_NEAR_CLIP.get()));
    }
}

/// 0x511EC8: the heat-seeking target, its lock bit and the cross-hair.
fn heat_seeking_lock(b: GPtr<u8>, front: GPtr<u8>) {
    let ped = Ped::from(find_player_ped(-1));
    let pd = ped.player_data().read();
    if rd::<u32>(pd, 0x94) == 0 {
        wr::<u32>(pd, 0x94, TIME_MS.get());
    }
    let last = rd::<GPtr<u8>>(pd, 0x98);
    let src = rd::<GPtr<u8>>(b, 0x28);
    let tgt = pick_target_for_heat_seeking_missile(
        f32::from_bits(rd::<u32>(src, 0)),
        f32::from_bits(rd::<u32>(src, 4)),
        f32::from_bits(rd::<u32>(src, 8)),
        f32::from_bits(rd::<u32>(front, 0)),
        f32::from_bits(rd::<u32>(front, 4)),
        f32::from_bits(rd::<u32>(front, 8)),
        f32::from_bits(0x3F99_999A),
        ped.ptr(),
        0,
        last,
    );
    let mut now = TIME_MS.get();
    let locked = if !tgt.is_null() && {
        let a0 = rd::<u32>(pd, 0xA0);
        let low_zero = u32::from(a0 & 0x7FFF_FFFF == 0);
        now.wrapping_sub(low_zero) > 1000
    } {
        let a0 = rd::<u32>(pd, 0xA0);
        let c = u32::from(1 < now);
        wr::<u32>(pd, 0xA0, ((c ^ a0) & 0x7FFF_FFFF) ^ a0);
        let tbit = rd::<u8>(tgt, 0x1C) & 1;
        wr::<u8>(b, 0x4C, tbit);
        let pf = Entity::from(ped).flags().read().bits();
        let pbit = (pf & 0xFF) as u8 & 1;
        Entity::from(ped).flags().write(EntityFlags::from_bits_retain(pf & 0xFFFF_FFFE));
        let tf = Entity::from(tgt).flags().read().bits() & 0xFFFF_FFFE;
        let tpos = entity_pos(tgt);
        Entity::from(tgt).flags().write(EntityFlags::from_bits_retain(tf));
        let ppos = entity_pos(ped.ptr());
        let clear = get_is_line_of_sight_clear(ppos, tpos, 1, 1, 0, 1, 0, 1, 0);
        let pf = Entity::from(ped).flags().read().bits();
        Entity::from(ped).flags().write(EntityFlags::from_bits_retain(pf ^ ((u32::from(pbit) ^ pf) & 1)));
        let tf = Entity::from(tgt).flags().read().bits();
        let saved = u32::from(rd::<u8>(b, 0x4C));
        Entity::from(tgt).flags().write(EntityFlags::from_bits_retain(tf ^ ((saved ^ tf) & 1)));
        let a0 = rd::<u32>(pd, 0xA0);
        wr::<u32>(pd, 0xA0, (u32::from(clear) << 31) | (a0 & 0x7FFF_FFFF));
        now = TIME_MS.get();
        clear
    } else {
        ((rd::<u32>(pd, 0xA0) >> 31) & 1) as u8
    };
    let tgt = if locked == 0 { GPtr::NULL } else { tgt };
    if tgt.is_null() || tgt != rd::<GPtr<u8>>(pd, 0x98) {
        wr::<u32>(pd, 0x94, now);
        now = TIME_MS.get();
    }
    if !tgt.is_null() {
        let p = Vector::from(entity_pos(tgt));
        weapon_effects_mark_target(
            0,
            p.x().read().to_bits(),
            p.y().read().to_bits(),
            p.z().read().to_bits(),
            0xFF,
            0xFF,
            0xFF,
            0x64,
            0x3FA6_6666,
            1,
        );
        now = TIME_MS.get();
    }
    let dt = now.wrapping_sub(rd::<u32>(pd, 0x94));
    g::<u32>(XHAIR_0).write(0);
    g::<u8>(XHAIR_R).write(0xFF);
    if dt > 0x5DC {
        g::<u8>(XHAIR_G).write(0);
        g::<u8>(XHAIR_B).write(0);
        g::<u32>(XHAIR_SIZE).write(0x3F80_0000);
    } else {
        g::<u8>(XHAIR_G).write(0xFF);
        g::<u8>(XHAIR_B).write(0xFF);
        g::<u32>(XHAIR_SIZE).write(0);
    }
    wr(pd, 0x98, tgt);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_ROCKET];

/// Globals of this module (none: the statics are accessed by address).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
