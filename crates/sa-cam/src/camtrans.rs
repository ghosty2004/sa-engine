//! PORT-CAM-2: camera transitions and shake (`CCamera::StartTransition`, `CCamera::ProcessShake(float)`).
//! Ported from the 1.0 US bytes; gta-reversed `Camera.cpp` and `docs/re/specs/CAM/CCamera.md` as reading
//! aids. Where they differ, the bytes win (see the notes on each function).

use sa_core::abi::HookReg;
use sa_core::rdata;
use sa_core::mem::GPtr;
use sa_core::timer::TIME_MS;
use sa_core::hook;
use sa_math::x87::X87;
use sa_pop::common::get_atan_of_xy;
use sa_world::world::common::find_player_vehicle;
use sa_world::world::cworld::{PLAYER_IN_FOCUS, PLAYER_INFO_SIZE, PLAYERS};

use crate::cam::{cross_product, vector_normalise};
use crate::camctl::{clean_up_old_reference, register_reference};
use crate::common::{active_cam, g, jne, jp, k, rd, wr, x};
use crate::handshaker::G_HAND_SHAKER;
use crate::views::{Camera, HandShaker};
use sa_core::views::Matrix;
use sa_core::view::View;

sa_core::globals! {
    list GLOBALS;
    /// `StartTransition`: interpolation duration from `MODE_SPECIAL_FIXED_FOR_SYPHON` (int32 1000)
    pub static TRANS_SYPHON_FIXED_DURATION @ 0x8CCCC4: i32 = 1000;
    /// its "stop catching up" fraction (0.8)
    pub static TRANS_SYPHON_FIXED_CATCH_UP @ 0x8CCCC8: f32 = 0.8;
    /// its "stop moving" fraction (0.2)
    pub static TRANS_SYPHON_FIXED_MOVING @ 0x8CCCCC: f32 = 0.2;
    /// `StartTransition`: interpolation duration into `MODE_AIMWEAPON` (int32 400)
    pub static TRANS_AIM_DURATION @ 0x8CCCBC: i32 = 400;
    /// its "stop catching up" fraction (1.0)
    pub static TRANS_AIM_CATCH_UP @ 0x8CCCC0: f32 = 1.0;
    /// its "stop moving" fraction (.bss, 0.0)
    pub static TRANS_AIM_MOVING @ 0xB70044: f32 = 0.0;
    /// `ProcessShake(float)`'s one-time initialisation flag of `gHandShaker[1..5]`
    pub static SHAKE_PARAMS_INITIALISED @ 0xB70048: u8 = 0;
}
pub use sa_world::bindings::multiply3x3_vm as multiply3x3;

/// Copies the 12 bytes of a `CVector` dword by dword (raw moves).
fn copy_vec(dst: GPtr<u8>, src: GPtr<u8>) {
    for i in 0..3 {
        wr::<u32>(dst, i * 4, rd::<u32>(src, i * 4));
    }
}

/// `GetATanOfXY(cam.front.x, cam.front.y)` of the active cam (front at cam +0x190), ST0.
fn front_atan(this: GPtr<u8>) -> X87 {
    let cam = active_cam(Camera::from(this));
    X87::from_f64_exact(get_atan_of_xy(cam.front().x().read(), cam.front().y().read()))
}

/// The inlined `CEntity::ChangeEntityReference(cam.m_pCamTargetEntity (+0x21C), this->m_pTargetEntity
/// (+0x958))`: clean up the old reference (when set) through the slot address taken before the call,
/// store the target, `RegisterReference` on whatever the slot then holds (no null check, as the bytes).
fn change_cam_target_reference(this: GPtr<u8>) {
    let camera = Camera::from(this);
    let slot = active_cam(Camera::from(this)).ptr().byte_add(0x21C);
    let old = slot.cast::<GPtr<u8>>().read();
    if !old.is_null() {
        clean_up_old_reference(old.into(), slot.cast::<u8>());
    }
    active_cam(Camera::from(this))
        .ptr().byte_add(0x21C)
        .cast::<GPtr<u8>>()
        .write(GPtr::<u8>::from(camera.target_entity().read()));
    let slot = active_cam(Camera::from(this)).ptr().byte_add(0x21C);
    register_reference(slot.cast::<GPtr<u8>>().read().into(), slot);
}

/// The active cam's fixed-mode vector (+0x154), source (+0x160) and up offset (+0x16C) from the camera's
/// (+0x860 / +0x86C / +0x878), dword by dword.
fn copy_fixed_mode(this: GPtr<u8>) {
    copy_vec(active_cam(Camera::from(this)).ptr().byte_add(0x154), this.byte_add(0x860));
    copy_vec(active_cam(Camera::from(this)).ptr().byte_add(0x160), this.byte_add(0x86C));
    copy_vec(active_cam(Camera::from(this)).ptr().byte_add(0x16C), this.byte_add(0x878));
}

/// Modes for which the target ped is turned to the camera's heading first (0x515236 chain).
const AIM_MODES_TURN_PED: [u16; 12] = [7, 8, 0x33, 0x22, 0x27, 0x28, 0x34, 0x2A, 0x2B, 0x2D, 0x2E, 0x29];

#[hook]
impl Camera {
    /// `ret 4`; entry `movzx eax, [esi+0x59]; nop; jmp 0x40479B`, a protection fragment doing `imul eax,
    /// eax, 0x238` and jumping back to 0x51520F. `old` = the active cam's mode at entry (u16 +0xC). 1.
    /// `m_bItsOkToLookJustAtThePlayer` (+0x3B) = 0, `m_bUseTransitionBeta` (+0x37) = 0, the "stop moving" /
    /// "stop catching up" fractions (+0xC10 / +0xC14) = 0.25 / 0.75. When `old` is one of the aiming modes
    /// and the target entity (+0x958, not null-checked) is a ped: its current and aiming rotation (+0x558 /
    /// +0x55C) = `GetATanOfXY(front) - pi/2` (both from the unrounded value). 2. Fixed-mode vector / source
    /// / up offset copied to the active cam, its target entity reference changed to +0x958, cam +2 = the
    /// camera's +0x2C. 3. `switch (newMode)` (table 0x515B80 / 0x515B64): 3 / 0x16: cam +0xC0 = 0; 4: after
    /// leaving a garage (+0x28) the horizontal angle (+0xBC) = `atan(front) + pi` and the transition beta
    /// (+0x9C) = 0; +0x35 sets +0x1B; with the active cam in mode 0x12: +0x37 = 1 and beta = `atan(front) +
    /// 235deg` (the bytes run the [-pi, pi] wrap and the `|a| <= pi/2` test on the constant 0.0 instead of
    /// the angle, so the +235deg branch is always taken; kept); 0x12 (`+0x2B == 1`, not after a garage):
    /// +0x37 = 1, beta = `atan(front)` (both arms of the mode-0xF test store the same); the aiming modes:
    /// horizontal angle = FPATAN of the player vehicle's (else the focused player ped's) matrix up row
    /// `atan2(up.x, up.y)` (sa-math f64 model), vertical angle (+0xAC) = 0; 0x1D: vertical angle = 15deg.
    /// 4. 4 <-> 0x12 just sets the cam mode; otherwise `CCam::Init` and the mode, keeping the horizontal
    /// angle (`fld`/`fstp`: a signalling NaN is quieted). 5. Duration (+0x7C) and fractions by (old, new)
    /// (the gr lambda; .data values at 0x8CCCBC..0x8CCCCC and 0xB70044 copied as dwords); a flag selects
    /// 350 instead of 600 ms for the target-coors duration. 6. Transition state (+0x58), start time
    /// (+0x78), +0x57; the interpolation start values (+0x890 / +0x89C / +0x8A8 / +0x118 / +0x11C) from the
    /// special-interp values or the active cam; steps 2 (cam +2 and the fixed-mode vectors) and the mode,
    /// the reference change and the state / start time again; FOV, vectors and angles saved (+0x170,
    /// +0x8B4, +0x8C0, +0x8CC, +0xF8, +0x108, +0x114). 7. Looking at the player (+0x2B): +0xC18 = 0, +0xC1C
    /// = 1.0, +0x80 = flag ? 350 : 600; else (with +0x50 == 1 the script values +0xC24..+0xC2C first) +0x80
    /// / +0xC18 / +0xC1C = +0x7C / +0xC10 / +0xC14.
    #[hook(addr = 0x515200, conv = thiscall, name = "CCamera::StartTransition", expect = "51 53 56 8B F1", this = "CCamera")]
    pub fn start_transition(self, new_mode: u32) {
        let bp = new_mode as u16;
        let old = active_cam(self).mode().read();
        self.its_ok_to_look_just_at_the_player().write(false);
        self.use_transition_beta().write(false);
        self.fraction_inter_to_stop_moving().write(f32::from_bits(0x3E80_0000)); // 0.25
        self.fraction_inter_to_stop_catch_up().write(f32::from_bits(0x3F40_0000)); // 0.75
        if AIM_MODES_TURN_PED.contains(&active_cam(self).mode().read())
            && rd::<u8>(self.target_entity().get().ptr(), 0x36) & 7 == 3
        {
            let a = front_atan(self.ptr()).fsub_m(k(0x3FC9_0FDB)); // pi/2 [0x858FE4]
            wr::<f32>(self.target_entity().get().ptr(), 0x558, a.to_f32());
            wr::<f32>(self.target_entity().get().ptr(), 0x55C, a.to_f32());
        }
        copy_vec(active_cam(self).ptr().byte_add(0x154), self.fixed_mode_vector().ptr());
        change_cam_target_reference(self.ptr());
        copy_vec(active_cam(self).ptr().byte_add(0x160), self.fixed_mode_source().ptr());
        copy_vec(active_cam(self).ptr().byte_add(0x16C), self.fixed_mode_up_off_set().ptr());
        active_cam(self).cam_looking_at_vector().write_raw(self.looking_at_vector().read_raw());

        match bp as i16 {
            3 | 0x16 => active_cam(self).beta_speed().write(0.0),
            4 => {
                if self.just_came_out_of_garage().read() {
                    let a = front_atan(self.ptr()).fadd_m(k(0x4049_0FDB)); // pi [0x858CB8]
                    active_cam(self).horizontal_angle().write(a.to_f32());
                    active_cam(self).transition_beta().write(0.0);
                }
                if self.target_just_came_off_train().read() {
                    self.cam_directly_in_front().write(true);
                }
                if active_cam(self).mode().read() == 0x12 {
                    self.use_transition_beta().write(true);
                    let a = front_atan(self.ptr());
                    let beta = a.fadd_m(wrap_test_on_zero());
                    active_cam(self).transition_beta().write(beta.to_f32());
                }
            }
            0x12 => {
                if self.looking_at_player().read_raw() == 1 && !self.just_came_out_of_garage().read() {
                    self.use_transition_beta().write(true);
                    let a = front_atan(self.ptr());
                    active_cam(self).transition_beta().write(a.to_f32());
                }
            }
            7 | 8 | 0x22 | 0x27..=0x2B | 0x2D | 0x2E | 0x33 | 0x34 => {
                let a = if !find_player_vehicle(-1, 0).is_null() {
                    let m1 = rd::<GPtr<u8>>(find_player_vehicle(-1, 0), 0x14);
                    let m2 = rd::<GPtr<u8>>(find_player_vehicle(-1, 0), 0x14);
                    x(rd::<f32>(m2, 0x10)).fpatan(x(rd::<f32>(m1, 0x14)))
                } else {
                    let id = isize::from(PLAYER_IN_FOCUS.get());
                    let ped =
                        g::<GPtr<u8>>(PLAYERS.wrapping_add((id * PLAYER_INFO_SIZE as isize) as usize)).read();
                    let m = Matrix::from(rd::<GPtr<u8>>(ped, 0x14));
                    x(m.forward().x().read()).fpatan(x(m.forward().y().read()))
                };
                active_cam(self).horizontal_angle().write(a.to_f32());
                active_cam(self).vertical_angle().write(0.0);
            }
            0x1D => active_cam(self).vertical_angle().write(f32::from_bits(0x3E86_0A92)), // 15deg
            _ => {}
        }

        let horiz = active_cam(self).horizontal_angle().read().to_bits();
        let cam = active_cam(self);
        let cur = cam.mode().read();
        if (cur == 4 && bp == 0x12) || (cur == 0x12 && bp == 4) {
            cam.mode().write(bp);
        } else {
            cam.init();
            active_cam(self).mode().write(bp);
            active_cam(self).horizontal_angle().write(x(f32::from_bits(horiz)).to_f32());
        }

        let short_target_time = durations(self, old, bp);

        self.transition_state().write(true);
        self.time_transition_start().write(TIME_MS.get());
        self.transition_just_started().write(true);
        if self.doing_special_interp().read() {
            copy_vec(self.starting_source_for_inter_pol().into(), self.source_during_inter().into());
            copy_vec(self.starting_target_for_inter_pol().into(), self.target_during_inter().into());
            copy_vec(self.starting_up_for_inter_pol().into(), self.up_during_inter().into());
            let (a, b) = (self.beta_during_inter_pol().read().to_bits(), self.alpha_during_inter_pol().read().to_bits());
            self.starting_alpha_for_inter_pol().write(f32::from_bits(b));
            self.starting_beta_for_inter_pol().write(f32::from_bits(a));
        } else {
            let cam = active_cam(self);
            copy_vec(self.starting_source_for_inter_pol().into(), cam.source().into());
            copy_vec(self.starting_target_for_inter_pol().into(), cam.target_coors_for_fudge_inter().into());
            copy_vec(self.starting_up_for_inter_pol().into(), cam.up().into());
            self.starting_alpha_for_inter_pol().write(cam.true_alpha().read());
            self.starting_beta_for_inter_pol().write(cam.true_beta().read());
        }
        active_cam(self).cam_looking_at_vector().write_raw(self.looking_at_vector().read_raw());
        copy_fixed_mode(self.ptr());
        active_cam(self).mode().write(bp);
        change_cam_target_reference(self.ptr());
        let cam = active_cam(self);
        self.transition_state().write(true);
        self.time_transition_start().write(TIME_MS.get());
        self.transition_just_started().write(true);
        self.starting_fov_for_inter_pol().write(cam.fov().read());
        copy_vec(self.source_speed_at_start_inter().into(), cam.source_speed_over_one_frame().into());
        copy_vec(self.target_speed_at_start_inter().into(), cam.target_speed_over_one_frame().into());
        copy_vec(self.up_speed_at_start_inter().into(), cam.up_over_one_frame().into());
        self.alpha_speed_at_start_inter().write(cam.alpha_speed_over_one_frame().read());
        self.beta_speed_at_start_inter().write(cam.beta_speed_over_one_frame().read());
        self.fov_speed_at_start_inter().write(cam.fov_speed_over_one_frame().read());

        if self.looking_at_player().read() {
            self.fraction_inter_to_stop_moving_target().write(0.0);
            self.fraction_inter_to_stop_catch_up_target().write(f32::from_bits(0x3F80_0000));
            self.transition_duration_target_coors().write(if short_target_time { 350 } else { 600 } as u32);
            return;
        }
        if self.script_parameters_set_for_interp().read_raw() == 1 {
            let (a, b, c) = (
                self.script_percentage_inter_to_stop_moving().read().to_bits(),
                self.script_percentage_inter_to_catch_up().read().to_bits(),
                self.script_time_for_interpolation().read(),
            );
            self.fraction_inter_to_stop_moving().write(f32::from_bits(a));
            self.fraction_inter_to_stop_catch_up().write(f32::from_bits(b));
            self.transition_duration().write(c);
        }
        let (d, a, b) = (
            self.transition_duration().read(),
            self.fraction_inter_to_stop_moving().read().to_bits(),
            self.fraction_inter_to_stop_catch_up().read().to_bits(),
        );
        self.transition_duration_target_coors().write(d);
        self.fraction_inter_to_stop_moving_target().write(f32::from_bits(a));
        self.fraction_inter_to_stop_catch_up_target().write(f32::from_bits(b));
    }
}

/// The beta offset `StartTransition` adds in mode 4 coming from 0x12 (0x5154CF..0x515554): the [-pi, pi]
/// wrap loops and the `fabs <= pi/2` test run on `fld 0.0` [0x858B50] (not on the angle, which stays in
/// ST1), so the result is always 235deg [0x8631DC]; 55deg [0x8631E0] is unreachable. Literal model.
fn wrap_test_on_zero() -> f32 {
    let pi = x(k(0x4049_0FDB)); // [0x858CB8]
    let two_pi = k(0x40C9_0FDB); // [0x858CBC]
    let mut z = x(rdata::ZERO.get()); // [0x858B50]
    if !jne(z, pi, 0x41) {
        loop {
            z = z.fsub_m(two_pi);
            if jne(z, pi, 0x41) {
                break;
            }
        }
    }
    let neg_pi = x(k(0xC049_0FDB)); // [0x858CC0]
    if !jp(z, neg_pi, 0x05) {
        loop {
            z = z.fadd_m(two_pi);
            if jp(z, neg_pi, 0x05) {
                break;
            }
        }
    }
    let abs = X87::from_f64_exact(z.to_f64().abs());
    if jne(abs, x(k(0x3FC9_0FDB)), 0x41) {
        k(0x4083_3FAF) // 235deg
    } else {
        k(0x3F75_BE0C) // 55deg
    }
}

/// `StartTransition`'s duration / fraction choice (0x515675..0x515844). Returns the flag (BL) that
/// selects the 350 ms target-coors duration.
fn durations(this: Camera, old: u16, new: u16) -> bool {
    let set = |m: u32, c: u32, d: u32| {
        this.fraction_inter_to_stop_moving().write(f32::from_bits(m));
        this.fraction_inter_to_stop_catch_up().write(f32::from_bits(c));
        this.transition_duration().write(d);
    };
    let bits = |gl: &sa_core::mem::Global<f32>| gl.ptr().cast::<u32>().read();
    let ibits = |gl: &sa_core::mem::Global<i32>| gl.ptr().cast::<u32>().read();
    this.transition_duration().write(1350);
    if new == 0xB {
        if old == 0x1C {
            this.transition_duration().write(1800);
            return false;
        }
    } else if new == 0x12 && matches!(old, 0x1C | 4 | 0xB | 0x23 | 0x35) {
        set(0x3DCC_CCCD, 0x3F66_6666, 750); // 0.1, 0.9
        return false;
    }
    if old == 0x23 {
        let (m, c, d) = (
            bits(&TRANS_SYPHON_FIXED_MOVING),
            bits(&TRANS_SYPHON_FIXED_CATCH_UP),
            ibits(&TRANS_SYPHON_FIXED_DURATION),
        );
        set(m, c, d);
        return false;
    }
    if old == 0xF {
        this.fraction_inter_to_stop_moving().write(f32::from_bits(0x3D4C_CCCD)); // 0.05
        this.fraction_inter_to_stop_catch_up().write(f32::from_bits(0x3F73_3333)); // 0.95
        return false;
    }
    let to_ped_list = if this.player_was_on_bike().read() && new == 4 {
        if old == 0x12 {
            this.transition_duration().write(800);
            this.fraction_inter_to_stop_moving().write(f32::from_bits(0x3CA3_D70A)); // 0.02
            this.fraction_inter_to_stop_catch_up().write(f32::from_bits(0x3F7A_E148)); // 0.98
            return false;
        }
        true
    } else {
        if (new == 0x12 || new == 0x16) && matches!(old, 0x27 | 0x28 | 0x34 | 0x29 | 0x2A | 0x2B | 0x2E) {
            set(0, 0x3F80_0000, 1);
            return false;
        }
        if new == 0x35 {
            let (m, c, d) = (
                bits(&TRANS_AIM_MOVING),
                bits(&TRANS_AIM_CATCH_UP),
                ibits(&TRANS_AIM_DURATION),
            );
            set(m, c, d);
            return true;
        }
        matches!(new, 4 | 0x1C | 0xB | 0x23)
    };
    if to_ped_list && matches!(old, 0x1C | 4 | 0xB | 0x35) {
        set(0x3DCC_CCCD, 0x3F66_6666, 350); // 0.1, 0.9
        return true;
    }
    this.transition_duration().write(1350);
    false
}

/// `gHandShaker[1..5]` parameters `ProcessShake(float)` sets once: (shaker, `m_lim.z` bits, twitch
/// frequency, twitch velocity bits). Common to all five: `m_lim.xy` 0.02, `m_motion` (0.0002, 0.0002,
/// 0.0001), `m_slow` (1.3, 1.3, 1.4), reaction min / max 0.3 / 1.0. Shaker 0 is untouched.
const SHAKER_INIT: [(isize, u32, u32, u32); 5] = [
    (1, 0x3C23_D70A, 15, 0x3A83_126F),
    (2, 0x3D23_D70A, 20, 0x3A83_126F),
    (3, 0x3C23_D70A, 10, 0x3A03_126F),
    (4, 0x3C23_D70A, 20, 0x3B03_126F),
    (5, 0x3C23_D70A, 2, 0x3B44_9BA6),
];

#[hook]
impl Camera {
    /// The argument is never read. The cam is the active one at entry. Once (byte 0xB70048): the
    /// `gHandShaker[1..5]` parameters ([`SHAKER_INIT`], dword stores). Then `hs = &gHandShaker[m_nShakeType
    /// (+0xCA0)]` (unchecked), `hs->Process(m_fShakeIntensity (+0xC90))`, `roll = (f32)(hs->m_ang.z *
    /// intensity)`; `front = Multiply3x3(front, hs->m_resultMat)`, normalised; `up = ((f32)sin(roll), 0,
    /// (f32)cos(roll))` (FSIN / FCOS: sa-math's f64 model); `r = front x up`, normalised, `up = r x front`;
    /// `front.x == 0 && front.y == 0` (`test ah,0x44`, NaN no) sets both to 0.0001; again `r = front x up`,
    /// normalised, `up = r x front`.
    ///
    /// The original leaves in EAX the last `CrossProduct` result, the address of its own stack local; both
    /// callers (0x51A72B, 0x52BA68) ignore it, so the port returns nothing.
    #[hook(addr = 0x516560, conv = thiscall, name = "CCamera::ProcessShake-float", expect = "83 EC 28 53 56 8B F1", this = "CCamera")]
    pub fn process_shake_float(self, _ratio: f32) {
        let cam = active_cam(self);
        if SHAKE_PARAMS_INITIALISED.get() == 0 {
            let base = G_HAND_SHAKER.ptr().cast::<u8>();
            for (i, lim_z, twitch_freq, twitch_vel) in SHAKER_INIT {
                let hs = base.byte_add(i * 0x94);
                for (off, v) in [
                    (0x0C, 0x3CA3_D70A), // m_lim 0.02, 0.02, z
                    (0x10, 0x3CA3_D70A),
                    (0x14, lim_z),
                    (0x18, 0x3951_B717), // m_motion 0.0002, 0.0002, 0.0001
                    (0x1C, 0x3951_B717),
                    (0x20, 0x38D1_B717),
                    (0x30, 0x3FA6_6666), // m_slow 1.3, 1.3, 1.4
                    (0x34, 0x3FA6_6666),
                    (0x38, 0x3FB3_3333),
                    (0x84, 0x3E99_999A), // m_scaleReactionMin 0.3
                    (0x88, 0x3F80_0000), // m_scaleReactionMax 1.0
                    (0x8C, twitch_freq),
                    (0x90, twitch_vel),
                ] {
                    wr::<u32>(hs, off, v);
                }
            }
            SHAKE_PARAMS_INITIALISED.set(1);
        }
        let ty = self.shake_type().read();
        let hs = G_HAND_SHAKER
            .ptr()
            .cast::<u8>()
            .byte_add(ty.wrapping_mul(0x94) as isize);
        HandShaker::from(hs).process(self.shake_intensity().read());
        let roll = x(rd::<f32>(hs, 8)).fmul_m(self.shake_intensity().read()).to_f32();

        let front = cam.front();
        let up = cam.up();
        let mut tmp = [0u32; 3];
        let tmp_p = GPtr::from_raw(tmp.as_mut_ptr()).cast::<u8>();
        multiply3x3(tmp_p, front.ptr(), hs.byte_add(0x3C));
        copy_vec(front.ptr(), tmp_p);
        vector_normalise(front.ptr().cast::<[f32;3]>());
        let s = x(roll).fsin().to_f32();
        up.x().write(s);
        up.y().write(0.0);
        let c = x(roll).fcos().to_f32();
        up.z().write(c);

        let mut r = [0u32; 3];
        let r_p = GPtr::from_raw(r.as_mut_ptr()).cast::<u8>();
        let mut out = [0u32; 3];
        let out_p = GPtr::from_raw(out.as_mut_ptr()).cast::<u8>();
        cross_product(r_p, front.into(), up.into());
        vector_normalise(r_p.cast::<[f32;3]>());
        let res = cross_product(out_p, r_p, front.ptr());
        copy_vec(up.ptr(), res);

        let zero = x(rdata::ZERO.get()); // [0x858B50]
        if !x(front.x().read()).fcom(zero).test_parity(0x44)
            && !x(front.y().read()).fcom(zero).test_parity(0x44)
        {
            front.x().write(f32::from_bits(0x38D1_B717));
            front.y().write(f32::from_bits(0x38D1_B717));
        }

        let res = cross_product(out_p, front.into(), up.into());
        copy_vec(r_p, res);
        vector_normalise(r_p.cast::<[f32;3]>());
        let res = cross_product(out_p, r_p, front.ptr());
        copy_vec(up.ptr(), res);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_CAMERA_START_TRANSITION, HOOK_CAMERA_PROCESS_SHAKE_FLOAT];
