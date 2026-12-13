//! PORT-CAM: `CCamera` getters, setters and small state changes (thiscall, `this` = `TheCamera`
//! 0xB6F028). Ported from the 1.0 US bytes; gta-reversed `Camera.cpp` and
//! `docs/re/specs/CAM/CCamera.md` as reading aids. Fields are reached through `this` (sa-core and
//! sa-world declare a few cells of `TheCamera` as globals already).

use sa_core::abi::HookReg;
use sa_core::rdata;
use sa_core::mem::{GBool, GPtr};
use sa_core::hook;
use sa_math::x87::X87;
use sa_world::collision::misc::CAM_COLLIDE_WITH_PEDS;

use crate::common::{active_cam, cam_of, rd, wr, x};
use crate::views::Camera;
use sa_world::views::Ped;
use sa_core::view::View;

sa_core::globals! {
    list GLOBALS;
    /// `CCamera::bDidWeProcessAnyCinemaCam`
    pub static DID_WE_PROCESS_ANY_CINEMA_CAM @ 0xB6EC2D: GBool = GBool::FALSE;
    /// `CGameLogic::n2PlayerPedInFocus` (eFocusedPlayer, default NONE = 2)
    pub static TWO_PLAYER_PED_IN_FOCUS @ 0x8A5E50: i32 = 2;
    /// `CCollision::bCamCollideWithVehicles`
    pub static CAM_COLLIDE_WITH_VEHICLES @ 0x8A5B14: GBool = GBool::TRUE;
    /// `CCollision::bCamCollideWithObjects`
    pub static CAM_COLLIDE_WITH_OBJECTS @ 0x8A5B15: GBool = GBool::TRUE;
}
pub use sa_world::bindings::intel_get_task_hold as get_task_hold;

/// `CCam::m_nMode` (int16, cam +0xC).
const CAM_MODE: isize = 0xC;
/// `CCam::m_nDirectionWasLooking` (int32, cam +0x28).
const CAM_DIRECTION: isize = 0x28;

#[hook]
impl Camera {
    #[hook(addr = 0x50AC00, conv = thiscall, name = "CCamera::Enable1rstPersonCamCntrlsScript", expect = "C6 41 41 01 C3", this = "CCamera")]
    pub fn enable_1st_person_cam_cntrls_script(self) {
        self.enable1rst_person_cam_cntrls_script().write(true);
    }

    #[hook(addr = 0x50AC10, conv = thiscall, name = "CCamera::Enable1rstPersonWeaponsCamera", expect = "C6 41 42 01 C3", this = "CCamera")]
    pub fn enable_1st_person_weapons_camera(self) {
        self.allow1rst_person_weapons_camera().write(true);
    }

    /// `&m_vecGameCamPos` (+0x908).
    #[hook(addr = 0x50AE50, conv = thiscall, name = "CCamera::GetGameCamPosition", expect = "8D 81 08 09 00 00", this = "CCamera")]
    pub fn get_game_cam_position(self) -> GPtr<u8> {
        self.game_cam_pos().ptr()
    }

    /// `fld m_fPositionAlongSpline` (+0x140).
    #[hook(addr = 0x50AF80, conv = thiscall, name = "CCamera::GetPositionAlongSpline", expect = "D9 81 40 01 00 00", this = "CCamera")]
    pub fn get_position_along_spline(self) -> X87 {
        x(self.position_along_spline().read())
    }

    #[hook(addr = 0x50AB40, conv = thiscall, name = "CCamera::DontProcessObbeCinemaCamera", expect = "C6 05 2D EC B6 00 00", this = "CCamera")]
    pub fn dont_process_obbe_cinema_camera(self) {
        DID_WE_PROCESS_ANY_CINEMA_CAM.set(GBool::FALSE);
    }

    #[hook(addr = 0x50C140, conv = thiscall, name = "CCamera::SetWideScreenOn", expect = "C6 41 3D 01 C6 41 3C 00", this = "CCamera")]
    pub fn set_wide_screen_on(self) {
        self.wide_screen_on().write(true);
        self.wants_to_switch_widescreen_off().write(false);
    }

    /// `+0x3C = (+0x3D == 1)`.
    #[hook(addr = 0x50C150, conv = thiscall, name = "CCamera::SetWideScreenOff", expect = "80 79 3D 01 0F 94 C0", this = "CCamera")]
    pub fn set_wide_screen_off(self) {
        let v = u8::from(self.wide_screen_on().read_raw() == 1);
        self.wants_to_switch_widescreen_off().write_raw(v);
    }

    /// `+0x4F = 1`, then a tail jump to `StartTransition` with the same argument.
    #[hook(addr = 0x515BC0, conv = thiscall, name = "CCamera::StartTransitionWhenNotFinishedInter", expect = "C6 41 4F 01 E9 37 F6 FF FF", this = "CCamera")]
    pub fn start_transition_when_not_finished_inter(self, mode: u16) {
        self.doing_special_interp().write(true);
        self.start_transition(mode as u32);
    }

    #[hook(addr = 0x50C280, conv = thiscall, name = "CCamera::AllowShootingWith2PlayersInCar", expect = "8A 44 24 04 88 41 44", this = "CCamera")]
    pub fn allow_shooting_with_2_players_in_car(self, allow: u8) {
        self.allow_shooting_with2_players_in_car().write_raw(allow);
    }

    #[hook(addr = 0x50BF80, conv = thiscall, name = "CCamera::SetMotionBlurAlpha", expect = "8B 44 24 04 89 81 A4 00 00 00", this = "CCamera")]
    pub fn set_motion_blur_alpha(self, alpha: i32) {
        self.motion_blur_add_alpha().write(alpha as u32);
    }

    #[hook(addr = 0x50C260, conv = thiscall, name = "CCamera::StartCooperativeCamMode", expect = "C6 41 43 01 C7 05 50 5E 8A 00 02 00 00 00", this = "CCamera")]
    pub fn start_cooperative_cam_mode(self) {
        self.cooperative_cam_mode().write(true);
        TWO_PLAYER_PED_IN_FOCUS.set(2);
    }

    #[hook(addr = 0x50C270, conv = thiscall, name = "CCamera::StopCooperativeCamMode", expect = "C6 41 43 00 C7 05 50 5E 8A 00 02 00 00 00", this = "CCamera")]
    pub fn stop_cooperative_cam_mode(self) {
        self.cooperative_cam_mode().write(false);
        TWO_PLAYER_PED_IN_FOCUS.set(2);
    }

    /// The float is copied as a dword.
    #[hook(addr = 0x50BF90, conv = thiscall, name = "CCamera::SetNearClipScript", expect = "8B 44 24 04 89 81 38 01 00 00", this = "CCamera")]
    pub fn set_near_clip_script(self, clip: u32) {
        self.near_clip_script().write(f32::from_bits(clip));
        self.use_near_clip_script().write(true);
    }

    /// The active cam's `m_fFOV` (cam +0xB4).
    #[hook(addr = 0x50AD20, conv = thiscall, name = "CCamera::FindCamFOV", expect = "0F B6 41 59 69 C0 38 02 00 00", this = "CCamera")]
    pub fn find_cam_fov(self) -> X87 {
        x(active_cam(self).fov().read())
    }

    /// `ret 4`: one unused stack argument. The camera collides with vehicles, objects and peds.
    #[hook(addr = 0x50CD80, conv = thiscall, name = "CCamera::CameraPedModeSpecialCases", expect = "B0 01 A2 14 5B 8A 00", this = "CCamera")]
    pub fn camera_ped_mode_special_cases(self, _unused: u32) {
        CAM_COLLIDE_WITH_VEHICLES.set(GBool::TRUE);
        CAM_COLLIDE_WITH_OBJECTS.set(GBool::TRUE);
        CAM_COLLIDE_WITH_PEDS.set(GBool::TRUE);
    }

    /// 2 when not fading, else `m_nFadeInOutFlag == 1`.
    #[hook(addr = 0x50ADF0, conv = thiscall, name = "CCamera::GetFadingDirection", expect = "8A 41 51 84 C0", this = "CCamera", preserve = "edx")]
    pub fn get_fading_direction(self) -> i32 {
        if !self.fading().read() {
            return 2;
        }
        i32::from(self.fade_in_out_flag().read() == 1)
    }

    /// Three dwords to +0x884.
    #[hook(addr = 0x50BD20, conv = thiscall, name = "CCamera::SetCamCutSceneOffSet", expect = "8B 44 24 04 8B 10", this = "CCamera")]
    pub fn set_cam_cut_scene_off_set(self, v: GPtr<u8>) {
        copy_vec(self.ptr(), 0x884, v);
    }

    /// Three dwords to +0x854.
    #[hook(addr = 0x50CB10, conv = thiscall, name = "CCamera::UpdateAimingCoors", expect = "8B 44 24 04 8B 10", this = "CCamera")]
    pub fn update_aiming_coors(self, v: GPtr<u8>) {
        copy_vec(self.ptr(), 0x854, v);
    }
}

/// The `mov edx,[eax]; mov [ecx],edx; ...` copy of a CVector as three dwords (x, y, z order).
fn copy_vec(dst: GPtr<u8>, off: isize, src: GPtr<u8>) {
    for i in 0..3 {
        let d = rd::<u32>(src, 4 * i);
        wr::<u32>(dst, off + 4 * i, d);
    }
}

#[hook]
impl Camera {
    #[hook(addr = 0x50AB10, conv = thiscall, name = "CCamera::ClearPlayerWeaponMode", expect = "33 C0 66 89 81 30 08 00 00", this = "CCamera")]
    pub fn clear_player_weapon_mode(self) {
        self.player_weapon_mode().mode().write(0);
        self.player_weapon_mode().max_zoom().write(1);
        self.player_weapon_mode().min_zoom().write(0xFFFF);
        self.player_weapon_mode().duration().write(0.0);
    }

    #[hook(addr = 0x50BFB0, conv = thiscall, name = "CCamera::SetNewPlayerWeaponMode", expect = "66 8B 44 24 04", this = "CCamera")]
    pub fn set_new_player_weapon_mode(self, mode: u16, max_zoom: u16, min_zoom: u16) {
        self.player_weapon_mode().mode().write(mode);
        self.player_weapon_mode().max_zoom().write(min_zoom);
        self.player_weapon_mode().min_zoom().write(max_zoom);
        self.player_weapon_mode().duration().write(0.0);
    }
}

/// `CCam::m_nMode` and `m_nDirectionWasLooking` of the active cam.
fn active_mode_dir(this: GPtr<u8>) -> (u16, i32) {
    let c = active_cam(Camera::from(this));
    (rd::<u16>(c.ptr(), CAM_MODE), rd::<i32>(c.ptr(), CAM_DIRECTION))
}

#[hook]
impl Camera {
    /// Mode 16 (1st person) and not looking forward (3).
    #[hook(addr = 0x50AE60, conv = thiscall, name = "CCamera::GetLookingLRBFirstPerson", expect = "0F B6 41 59 69 C0 38 02 00 00", this = "CCamera")]
    pub fn get_looking_lrb_first_person(self) -> u8 {
        let (mode, dir) = active_mode_dir(self.ptr());
        u8::from(mode == 0x10 && dir != 3)
    }

    /// Mode 16 and looking forward (3).
    #[hook(addr = 0x50AED0, conv = thiscall, name = "CCamera::GetLookingForwardFirstPerson", expect = "0F B6 41 59 69 C0 38 02 00 00", this = "CCamera")]
    pub fn get_looking_forward_first_person(self) -> u8 {
        let (mode, dir) = active_mode_dir(self.ptr());
        u8::from(mode == 0x10 && dir == 3)
    }

    /// The active cam's direction in modes 0x12, 0x10, 0x16 and 4 unless it is 3; 3 otherwise.
    #[hook(addr = 0x50AE90, conv = thiscall, name = "CCamera::GetLookDirection", expect = "0F B6 41 59 69 C0 38 02 00 00", this = "CCamera")]
    pub fn get_look_direction(self) -> i32 {
        let (mode, dir) = active_mode_dir(self.ptr());
        if matches!(mode, 0x12 | 0x10 | 0x16 | 4) && dir != 3 {
            dir
        } else {
            3
        }
    }

    #[hook(addr = 0x50CAE0, conv = thiscall, name = "CCamera::TakeControlWithSpline", expect = "32 C0 88 41 2B", this = "CCamera")]
    pub fn take_control_with_spline(self, switch_type: u16) {
        self.looking_at_player().write(false);
        self.looking_at_vector().write(false);
        self.cutscene_finished().write(false);
        self.mode_to_go_to().write(0x11);
        self.type_of_switch().write(switch_type);
        self.start_inter_script().write(true);
    }

    /// 0 when `m_fFadeAlpha == 0.0` (`fcomp` with 0x858B50, `test ah,0x44; jp`: -0.0 also counts as 0, NaN
    /// does not), 2 when its bits are 255.0, else 1.
    #[hook(addr = 0x50AE20, conv = thiscall, name = "CCamera::GetScreenFadeStatus", expect = "D9 81 FC 0B 00 00", this = "CCamera")]
    pub fn get_screen_fade_status(self) -> i32 {
        let a = self.fade_alpha().read();
        if !x(a).fcom(x(rdata::ZERO.get())).test_parity(0x44) {
            return 0;
        }
        if a.to_bits() == 0x437F_0000 { 2 } else { 1 }
    }

    /// The entity is among the first `m_nExtraEntitiesCount` (+0xC48) of `m_pExtraEntity[]` (+0xC4C).
    #[hook(addr = 0x50CE80, conv = thiscall, name = "CCamera::IsExtraEntityToIgnore", expect = "8B 91 48 0C 00 00", this = "CCamera")]
    pub fn is_extra_entity_to_ignore(self, e: GPtr<u8>) -> u8 {
        let n = self.extra_entities_count().read();
        let mut i = 0;
        while i < n {
            if rd::<GPtr<u8>>(self.ptr(), 0xC4C + 4 * i as isize) == e {
                return 1;
            }
            i += 1;
        }
        0
    }

    /// The two percentages times 0.01 (0x858C58).
    #[hook(addr = 0x50C030, conv = thiscall, name = "CCamera::SetParametersForScriptInterpolation", expect = "D9 44 24 04 8B 44 24 0C", this = "CCamera")]
    pub fn set_parameters_for_script_interpolation(self, stop_moving: f32, catch_up: f32, time: u32) {
        let a = x(stop_moving).fmul_m(rdata::ONE_HUNDREDTH.get());
        self.script_time_for_interpolation().write(time);
        self.script_parameters_set_for_interp().write(true);
        self.script_percentage_inter_to_stop_moving().write(a.to_f32());
        let b = x(catch_up).fmul_m(rdata::ONE_HUNDREDTH.get());
        self.script_percentage_inter_to_catch_up().write(b.to_f32());
    }

    #[hook(addr = 0x50BF40, conv = thiscall, name = "CCamera::SetMotionBlur", expect = "8B 44 24 04 8B 54 24 08", this = "CCamera")]
    pub fn set_motion_blur(self, r: i32, g: i32, b: i32, a: i32, kind: i32) {
        self.blur_red().write(r as u32);
        self.blur_green().write(g as u32);
        self.blur_blue().write(b as u32);
        self.blur_type().write(kind);
        self.motion_blur().write(a as u32);
    }

    /// The player weapon mode (+0x830) is one of 7, 0x22, 8, 0x33, 0x2D, 0x2E, 0x41.
    #[hook(addr = 0x50BFF0, conv = thiscall, name = "CCamera::Using1stPersonWeaponMode", expect = "66 8B 81 30 08 00 00", this = "CCamera")]
    pub fn using_1st_person_weapon_mode(self) -> u8 {
        u8::from(matches!(
            self.player_weapon_mode().mode().read(),
            7 | 0x22 | 8 | 0x33 | 0x2D | 0x2E | 0x41
        ))
    }
}

/// `this->m_pExtraEntity[this->m_nExtraEntitiesCount++] = e` (the `mov [esi+ecx*4+0xC4C]; inc` pairs).
fn add_extra_entity(this: GPtr<u8>, e: GPtr<u8>) {
    let camera = Camera::from(this);
    let n = camera.extra_entities_count().read();
    wr::<GPtr<u8>>(this, 0xC4C + (n as isize) * 4, e);
    camera.extra_entities_count().write(camera.extra_entities_count().read().wrapping_add(1));
}

#[hook]
impl Camera {
    /// Collide with everything; a ped in a vehicle (`+0x46C` bit 8) adds its vehicle (`+0x58C`) to the
    /// extra entities.
    #[hook(addr = 0x50CDA0, conv = thiscall, name = "CCamera::CameraPedAimModeSpecialCases", expect = "B0 01 A2 14 5B 8A 00", this = "CCamera")]
    pub fn camera_ped_aim_mode_special_cases(self, ped: Ped) {
        CAM_COLLIDE_WITH_VEHICLES.set(GBool::TRUE);
        CAM_COLLIDE_WITH_OBJECTS.set(GBool::TRUE);
        CAM_COLLIDE_WITH_PEDS.set(GBool::TRUE);
        if ped.ped_flags().read().bits() & 0x100 == 0 {
            return;
        }
        let veh = ped.vehicle().get();
        if veh.is_null() {
            return;
        }
        add_extra_entity(self.ptr(), veh.ptr());
    }

    /// No extra entities; with a ped whose `GetTaskHold(false)` task holds an entity (task +8), that entity
    /// is the one extra entity.
    #[hook(addr = 0x50CD30, conv = thiscall, name = "CCamera::CameraGenericModeSpecialCases", expect = "8B 44 24 04 85 C0", this = "CCamera")]
    pub fn camera_generic_mode_special_cases(self, ped: GPtr<u8>) {
        let ped_view = Ped::from(ped);
        self.extra_entities_count().write(0);
        if ped.is_null() {
            return;
        }
        let task = get_task_hold(ped_view.intelligence().read(), 0);
        if task.is_null() {
            return;
        }
        let held = rd::<GPtr<u8>>(task, 8);
        if held.is_null() {
            return;
        }
        add_extra_entity(self.ptr(), held);
    }

    /// The finish time (cam +0x10) of the active cam when it is in MODE_FLYBY (0x11), else of the other cam
    /// (`(active + 1) % 2`, signed) when that one is, else 0.
    #[hook(addr = 0x50AD90, conv = thiscall, name = "CCamera::GetCutSceneFinishTime", expect = "0F B6 41 59 8B D0", this = "CCamera")]
    pub fn get_cut_scene_finish_time(self) -> u32 {
        let active = i32::from(self.active_cam().read());
        let c = cam_of(self, active);
        if rd::<u16>(c.ptr(), CAM_MODE) == 0x11 {
            return c.finish_time().read();
        }
        let c = cam_of(self, (active + 1) % 2);
        if rd::<u16>(c.ptr(), CAM_MODE) == 0x11 {
            c.finish_time().read()
        } else {
            0
        }
    }

    /// Pos to +0x86C (the address computed in the protection chunk at 0x401D1C), up to +0x878, then
    /// `m_bGarageFixedCamPositionSet` (+0x4E) = false.
    #[hook(addr = 0x50BEC0, conv = thiscall, name = "CCamera::SetCamPositionForFixedMode", expect = "8B 54 24 04 56", this = "CCamera")]
    pub fn set_cam_position_for_fixed_mode(self, pos: GPtr<u8>, up: GPtr<u8>) {
        copy_vec(self.ptr(), 0x86C, pos);
        copy_vec(self.ptr(), 0x878, up);
        self.garage_fixed_cam_position_set().write(false);
    }

    /// Zoom 0 / 1 / 2 set +0xD8 to 0.25 / 1.5 / 2.9; any other value leaves it; `m_bUseScriptZoomValuePed`
    /// (+0x38) = 1 in every case.
    #[hook(addr = 0x50C160, conv = thiscall, name = "CCamera::SetZoomValueFollowPedScript", expect = "66 8B 44 24 04", this = "CCamera")]
    pub fn set_zoom_value_follow_ped_script(self, zoom: u16) {
        match zoom {
            0 => self.ped_zoom_value_script().write(f32::from_bits(0x3E80_0000)),
            1 => self.ped_zoom_value_script().write(f32::from_bits(0x3FC0_0000)),
            2 => self.ped_zoom_value_script().write(f32::from_bits(0x4039_999A)),
            _ => {}
        }
        self.use_script_zoom_value_ped().write(true);
    }

    /// With `m_bWantsToSwitchWidescreenOff` (+0x3C) clear, `m_fScreenReductionPercentage` (+0x134) = active
    /// FOV * 0.3 (0x858C24), +0x16C = 1.0, +0x144 = 30.0; otherwise both widescreen flags and the three
    /// floats are cleared.
    #[hook(addr = 0x50B890, conv = thiscall, name = "CCamera::ProcessWideScreenOn", expect = "8A 51 3C 33 C0", this = "CCamera")]
    pub fn process_wide_screen_on(self) {
        if !self.wants_to_switch_widescreen_off().read() {
            let v = x(active_cam(self).fov().read()).fmul_m(rdata::THREE_TENTHS.get());
            self.wide_screen_reduction_amount().write(f32::from_bits(0x3F80_0000));
            self.screen_reduction_percentage().write(f32::from_bits(0x41F0_0000));
            self.fov_wide_screen().write(v.to_f32());
        } else {
            self.wants_to_switch_widescreen_off().write(false);
            self.wide_screen_on().write(false);
            self.screen_reduction_percentage().write(0.0);
            self.fov_wide_screen().write(0.0);
            self.wide_screen_reduction_amount().write(0.0);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_CAMERA_ENABLE_1ST_PERSON_CAM_CNTRLS_SCRIPT,
    HOOK_CAMERA_ENABLE_1ST_PERSON_WEAPONS_CAMERA,
    HOOK_CAMERA_GET_GAME_CAM_POSITION,
    HOOK_CAMERA_GET_POSITION_ALONG_SPLINE,
    HOOK_CAMERA_DONT_PROCESS_OBBE_CINEMA_CAMERA,
    HOOK_CAMERA_SET_WIDE_SCREEN_ON,
    HOOK_CAMERA_SET_WIDE_SCREEN_OFF,
    HOOK_CAMERA_START_TRANSITION_WHEN_NOT_FINISHED_INTER,
    HOOK_CAMERA_ALLOW_SHOOTING_WITH_2_PLAYERS_IN_CAR,
    HOOK_CAMERA_SET_MOTION_BLUR_ALPHA,
    HOOK_CAMERA_START_COOPERATIVE_CAM_MODE,
    HOOK_CAMERA_STOP_COOPERATIVE_CAM_MODE,
    HOOK_CAMERA_SET_NEAR_CLIP_SCRIPT,
    HOOK_CAMERA_FIND_CAM_FOV,
    HOOK_CAMERA_CAMERA_PED_MODE_SPECIAL_CASES,
    HOOK_CAMERA_GET_FADING_DIRECTION,
    HOOK_CAMERA_SET_CAM_CUT_SCENE_OFF_SET,
    HOOK_CAMERA_UPDATE_AIMING_COORS,
    HOOK_CAMERA_CLEAR_PLAYER_WEAPON_MODE,
    HOOK_CAMERA_SET_NEW_PLAYER_WEAPON_MODE,
    HOOK_CAMERA_GET_LOOKING_LRB_FIRST_PERSON,
    HOOK_CAMERA_GET_LOOKING_FORWARD_FIRST_PERSON,
    HOOK_CAMERA_GET_LOOK_DIRECTION,
    HOOK_CAMERA_TAKE_CONTROL_WITH_SPLINE,
    HOOK_CAMERA_GET_SCREEN_FADE_STATUS,
    HOOK_CAMERA_IS_EXTRA_ENTITY_TO_IGNORE,
    HOOK_CAMERA_SET_PARAMETERS_FOR_SCRIPT_INTERPOLATION,
    HOOK_CAMERA_SET_MOTION_BLUR,
    HOOK_CAMERA_USING_1ST_PERSON_WEAPON_MODE,
    HOOK_CAMERA_CAMERA_PED_AIM_MODE_SPECIAL_CASES,
    HOOK_CAMERA_CAMERA_GENERIC_MODE_SPECIAL_CASES,
    HOOK_CAMERA_GET_CUT_SCENE_FINISH_TIME,
    HOOK_CAMERA_SET_CAM_POSITION_FOR_FIXED_MODE,
    HOOK_CAMERA_SET_ZOOM_VALUE_FOLLOW_PED_SCRIPT,
    HOOK_CAMERA_PROCESS_WIDE_SCREEN_ON,
];
