//! What the game keeps per player: the player ped's data, the remote-controlled vehicle, the skin, the
//! parachute the player may need. Ported from the 1.0 US bytes (gta-reversed `PlayerInfo.cpp`,
//! `PlayerPedData.cpp`, `docs/re/specs/PED/CPlayerInfo*.md` as reading aids).

use sa_core::abi::HookReg;
use sa_core::view::View;
use sa_core::views::{Entity, Physical, Vector};
use sa_core::{hook, orig};
use sa_world::views::{Ped, VehicleKind};
use sa_world::world::cworld::in_vehicle;

use crate::views::{HsMissileLos, PlayerFlags, PlayerInfo, PlayerPedData, PlayerState, Wanted};

use crate::common::*;

const THE_CAMERA: usize = 0xB6F028;
const MODEL_GUN_PARA: i32 = 0x173;
const VTABLE_POLICE_SCANNER_AUDIO_ENTITY: u32 = 0x85F368;
const CLOTHES_DESC_SIZE: u32 = 0x78;

pub use sa_world::bindings::clothes_desc_ctor;
pub use sa_core::bindings::crt_strncpy;
pub use sa_core::bindings::get_atan_of_xy;
pub use sa_rwcore::bindings::rw_texture_destroy;
pub use sa_stream::bindings::calculate_ground_height as camera_calculate_ground_height;
pub use sa_world::bindings::is_coop_game_going_on;
pub use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
pub use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
pub use sa_world::bindings::entity_register_reference as register_reference;
pub use sa_core::bindings::crt_new as operator_new;
orig! {
    pub fn get_skin_texture(name: GPtr<u8>) -> GPtr<u8> = cdecl 0x6FFA10 => unported;
    pub fn clothes_desc_initialise(d: GPtr<u8>) = thiscall 0x5A78F0 => crate::clothes::desc_initialise;
}

#[hook]
impl PlayerInfo {
    #[hook(addr = 0x56DAB0, conv = thiscall, name = "CPlayerInfo::IsPlayerInRemoteMode", expect = "8B 81 B0 00 00 00", this = "CPlayerInfo")]
    pub fn is_player_in_remote_mode(self) -> u8 {
        if self.remote_vehicle().is_some() {
            return 1;
        }
        self.after_remote_vehicle_explosion().read() as u8
    }

    /// The vehicle the player sits in, else the player ped.
    fn vehicle_or_ped(self) -> Physical {
        let ped = self.ped().get();
        if in_vehicle(ped)
            && let Some(vehicle) = ped.vehicle().read()
        {
            return vehicle.into();
        }
        ped.into()
    }

    #[hook(addr = 0x56DF50, conv = thiscall, name = "CPlayerInfo::GetSpeed_Hook", expect = "8B 01 8B 88 6C 04 00 00", this = "CPlayerInfo")]
    pub fn get_speed(self, out: Vector) -> Vector {
        out.copy_from(self.vehicle_or_ped().move_speed());
        out
    }

    /// The entry is `mov eax, [ecx]; nop; jmp 0x4013C9` into the shared body.
    #[hook(addr = 0x56DFB0, conv = thiscall, name = "CPlayerInfo::GetPos_Hook", expect = "8B 01 90 E9 11 34 E9 FF", this = "CPlayerInfo")]
    pub fn get_pos(self, out: Vector) -> Vector {
        out.copy_from(self.vehicle_or_ped().position());
        out
    }

    #[hook(addr = 0x56E550, conv = thiscall, name = "CPlayerInfo::IsRestartingAfterDeath", expect = "80 B9 DC 00 00 00 01", this = "CPlayerInfo")]
    pub fn is_restarting_after_death(self) -> u8 {
        (self.state().read() == PlayerState::HasDied) as u8
    }

    #[hook(addr = 0x56E560, conv = thiscall, name = "CPlayerInfo::IsRestartingAfterArrest", expect = "80 B9 DC 00 00 00 02", this = "CPlayerInfo")]
    pub fn is_restarting_after_arrest(self) -> u8 {
        (self.state().read() == PlayerState::HasBeenArrested) as u8
    }

    #[hook(addr = 0x56E570, conv = thiscall, name = "CPlayerInfo::IsRestartingAfterMissionFailed", expect = "80 B9 DC 00 00 00 03", this = "CPlayerInfo")]
    pub fn is_restarting_after_mission_failed(self) -> u8 {
        (self.state().read() == PlayerState::FailedMission) as u8
    }

    /// Health only rises: the sum is capped at the player's maximum (a byte, as f32), and a cap below the
    /// current health keeps it.
    #[hook(addr = 0x56EAB0, conv = thiscall, name = "CPlayerInfo::AddHealth", expect = "DB 44 24 04 0F B6 81 4F 01 00 00", this = "CPlayerInfo")]
    pub fn add_health(self, amount: i32) {
        let ped = self.ped().get();
        let health = ped.health().read();
        let sum = xi(amount).fadd_m(health);
        let max = xi(i32::from(self.max_health().read())).to_f32();
        let below = !sum.fcom(x(max)).test_parity(5);
        let capped = if below { sum } else { x(max) };
        if !capped.fcom(x(health)).test_parity(5) {
            ped.health().write(health);
            return;
        }
        ped.health().write(if below { sum.to_f32() } else { max });
    }

    /// Scores the car `(10 - distance) * (1 - |angle| / 2pi)`, with the angle between the ped's heading
    /// (`GetATanOfXY` of its forward vector, stored as f32) and the direction to the car (used from ST0),
    /// wrapped into [-pi, pi]; a score at least as good as the best (ordered) takes its place.
    #[hook(addr = 0x56DAD0, conv = thiscall, name = "CPlayerInfo::EvaluateCarPosition", expect = "53 55 56 8B 74 24 14", this = "CPlayerInfo")]
    pub fn evaluate_car_position(self, car: Entity, ped: Ped, distance: f32, best: GPtr<f32>, best_vehicle: GPtr<GPtr<u8>>) {
        const PI: f32 = f32::from_bits(0x4049_0FDB);
        const TWO_PI: f32 = f32::from_bits(0x40C9_0FDB);
        let forward = ped.matrix().get().forward();
        let heading = X87::from_f64_exact(get_atan_of_xy(forward.x().read(), forward.y().read())).to_f32();
        let car_pos = car.position();
        let ped_pos = ped.position();
        let dy = x(car_pos.y().read()).fsub_m(ped_pos.y().read()).to_f32();
        let dx = x(car_pos.x().read()).fsub_m(ped_pos.x().read()).to_f32();
        let direction = X87::from_f64_exact(get_atan_of_xy(dx, dy));
        let mut angle = x(heading).fsub(direction);
        if !angle.fcom(x(PI)).test_any(0x41) {
            loop {
                angle = angle.fsub_m(TWO_PI);
                if angle.fcom(x(PI)).test_any(0x41) {
                    break;
                }
            }
        }
        if !angle.fcom(x(-PI)).test_parity(5) {
            loop {
                angle = angle.fadd_m(TWO_PI);
                if angle.fcom(x(-PI)).test_parity(5) {
                    break;
                }
            }
        }
        if !angle.fcom(x(0.0)).test_parity(5) {
            angle = angle.fchs();
        }
        let alignment = x(1.0).fsub(angle.fmul_m(f32::from_bits(0x3E22_F983)));
        let score = alignment.fmul(x(10.0).fsub_m(distance));
        if !score.fcom(x(best.read())).test_any(1) {
            best.write(score.to_f32());
            best_vehicle.write(car.ptr());
        }
    }

    /// Keeps the reference the game's entity tracking needs: the old vehicle forgets the slot, the new one
    /// registers it.
    #[hook(addr = 0x56DA80, conv = thiscall, name = "CPlayerInfo::SetLastTargetVehicle", expect = "56 8D B1 D8 00 00 00", this = "CPlayerInfo")]
    pub fn set_last_target_vehicle(self, vehicle: GPtr<u8>) {
        let slot = self.last_target_vehicle();
        if let Some(old) = slot.read() {
            clean_up_old_reference(old.into(), slot.ptr());
        }
        slot.set(vehicle.into());
        if !vehicle.is_null() {
            register_reference(vehicle.into(), slot.ptr());
        }
    }

    #[hook(addr = 0x56EA80, conv = thiscall, name = "CPlayerInfo::DeletePlayerSkin", expect = "56 8B F1 8B 86 84 01 00 00", this = "CPlayerInfo")]
    pub fn delete_player_skin(self) {
        let texture = self.skin_texture().read();
        if !texture.is_none() {
            rw_texture_destroy(texture.into());
            self.skin_texture().write(None);
        }
    }

    #[hook(addr = 0x571920, conv = thiscall, name = "CPlayerInfo::Constructor", expect = "53 56 57 8B F9", this = "CPlayerInfo")]
    pub fn constructor(self) -> Self {
        self.player_data().construct();
        self.skin_texture().write(None);
        self.parachute_requested().write(false);
        self.parachute_timer().write(0);
        self
    }

    #[hook(addr = 0x56F7D0, conv = thiscall, name = "CPlayerInfo::LoadPlayerSkin", expect = "56 8B F1 8B 86 84 01 00 00", this = "CPlayerInfo")]
    pub fn load_player_skin(self) {
        // `DeletePlayerSkin`, inlined
        self.delete_player_skin_port();
        self.skin_texture().write(get_skin_texture(self.skin_name().ptr()).into());
    }

    #[hook(addr = 0x5717F0, conv = thiscall, name = "CPlayerInfo::SetPlayerSkin", expect = "8B 44 24 04 56", this = "CPlayerInfo")]
    pub fn set_player_skin(self, name: GPtr<u8>) {
        crt_strncpy(self.skin_name().ptr(), name, 32);
        // `DeletePlayerSkin`, inlined
        self.delete_player_skin_port();
        self.skin_texture().write(get_skin_texture(self.skin_name().ptr()).into());
    }

    fn release_parachute(self) {
        if self.parachute_requested().read() {
            set_model_is_deletable(MODEL_GUN_PARA);
            self.parachute_requested().write(false);
            self.parachute_timer().write(0);
        }
    }

    /// Keeps the parachute model loaded while the player flies a helicopter or a plane more than 50 above the
    /// ground (a 5 s timer, counted down by `_ftol(timestep * 0.02 * 1000)`), and lets it go otherwise; in a
    /// two-player game it is let go unless `keep` is set.
    #[hook(addr = 0x56EB30, conv = thiscall, name = "CPlayerInfo::StreamParachuteWeapon", expect = "56 8B F1 E8 58 28 ED FF", this = "CPlayerInfo")]
    pub fn stream_parachute_weapon(self, keep: u32) {
        let coop = is_coop_game_going_on();
        let keep = keep as u8;
        if coop != 0 {
            if keep == 0 {
                self.release_parachute();
            }
            return;
        }
        if keep == 0 {
            self.release_parachute();
            return;
        }
        if let Some(ped) = self.ped().read()
            && in_vehicle(ped)
            && let Some(vehicle) = ped.vehicle().read()
            && matches!(vehicle.sub_kind().read(), VehicleKind::Heli | VehicleKind::Plane)
        {
            let step = ftol32(x(sa_core::timer::TIME_STEP.get()).fmul_m(f32::from_bits(0x3CA3_D70A)).fmul_m(1000.0)) as u32;
            let left = self.parachute_timer().read();
            if left > step {
                self.parachute_timer().write(left - step);
            } else {
                let z = vehicle.position().z().read();
                let ground = X87::from_f64_exact(camera_calculate_ground_height(GPtr::from_addr(THE_CAMERA), 0).to_f64());
                let height = x(z).fsub(ground);
                self.parachute_timer().write(if !height.fcom(x(50.0)).test_any(0x41) { 5000 } else { 0 });
            }
        }
        if self.parachute_timer().read() == 0 {
            self.release_parachute();
            return;
        }
        request_model(MODEL_GUN_PARA, 4);
        self.parachute_requested().write(true);
    }
}

#[hook]
impl PlayerPedData {
    #[hook(addr = 0x56F210, conv = thiscall, name = "CPlayerPedData::SetInitialState", expect = "83 EC 0C 53 33 DB", this = "CPlayerPedData")]
    pub fn set_initial_state(self) {
        self.arresting_cop().write(None);
        self.fight_movement().x().write(0.0);
        self.fight_movement().y().write(0.0);
        self.target_bone_offset().x().write(0.0);
        self.target_bone_offset().y().write(0.0);
        let flags = self
            .flags()
            .read()
            .difference(
                PlayerFlags::STOPPED_MOVING
                    | PlayerFlags::ADRENALINE
                    | PlayerFlags::HAVE_TARGET_SELECTED
                    | PlayerFlags::FREE_AIMING
                    | PlayerFlags::JUST_BEEN_SNACKING
                    | PlayerFlags::IN_VEHICLE_DONT_ALLOW_WEAPON_CHANGE,
            )
            .union(PlayerFlags::CAN_BE_DAMAGED | PlayerFlags::RENDER_WEAPON);
        self.move_blend_ratio().write(0.0);
        self.chosen_weapon().write(0);
        self.stand_still_timer().write(0);
        self.car_danger_counter().write(0);
        self.danger_car().write(GPtr::NULL);
        self.hit_anim_delay_timer().write(0);
        self.attack_button_counter().write(0.0);
        self.adrenaline_end_time().write(0);
        self.drunkenness().write(0);
        self.fade_drunkenness().write(0);
        self.drug_level().write(0);
        self.script_limit_to_gang_size().write(99);
        self.fps_move_heading().write(0.0);
        self.look_pitch().write(0.0);
        self.skate_board_speed().write(0.0);
        self.gun_spin_speed().write(0.0);
        self.gun_spin_angle().write(0.0);
        self.last_time_firing().write(0);
        self.target_bone().write(0);
        self.target_bone_offset().z().write(0.0);
        self.bus_fares_collected().write(0);
        self.player_sprint_disabled().write(false);
        self.dont_allow_weapon_change().write(false);
        self.force_interior_lighting().write(false);
        self.pad_down_pressed_in_milliseconds().write(0);
        self.pad_up_pressed_in_milliseconds().write(0);
        self.flags().write(flags);
        self.players_gang_active().write(true);
        self.wetness().write(0);
        self.time_can_run().write(X87::from_f64_exact(get_fat_and_muscle_modifier(7)).to_f32());
        self.move_speed().write(0.0);
        self.breath().write(X87::from_f64_exact(get_fat_and_muscle_modifier(8)).to_f32());
        let flags = self.flags().read().difference(PlayerFlags::REQUIRE_HANDLE_BREATH);
        self.fire_hs_missile_pressed_time().write(0);
        self.last_hs_missile_target().write(None);
        self.current_prostitute_ped().write(None);
        self.last_prostitute_shagged().write(None);
        self.flags().write(flags);
        self.last_hs_missile_los().write(HsMissileLos::LAST_HS_MISSILE_LOS);
        self.model_index_of_last_building_shot().write(u32::MAX);
    }

    /// What both constructors do to the player data, `SetInitialState` included.
    fn construct(self) {
        self.wanted().write(None);
        self.ped_clothes_desc().write(GPtr::NULL);
        self.melee_weapon_anim_referenced().write(0);
        self.melee_weapon_anim_referenced_extra().write(0);
        self.set_initial_state();
        self.special_atomic().write(None);
        self.fire_hs_missile_pressed_time().write(0);
        self.last_hs_missile_target().write(None);
        self.last_hs_missile_los().write(HsMissileLos::LAST_HS_MISSILE_LOS);
    }

    #[hook(addr = 0x56F810, conv = thiscall, name = "CPlayerPedData::Constructor", expect = "56 8B F1 57 33 FF", this = "CPlayerPedData")]
    pub fn constructor(self) -> Self {
        self.construct();
        self
    }

    /// Allocates the wanted record (its police-scanner audio entity half constructed inline: the vtable and the
    /// sound's entity) and the clothes description when missing, then initialises both. No SEH frame around the
    /// clothes constructor: nothing in it can throw.
    #[hook(addr = 0x571880, conv = thiscall, name = "CPlayerPedData::AllocateData", expect = "6A FF 68 EB CD 83 00", this = "CPlayerPedData")]
    pub fn allocate_data(self) {
        if self.wanted().read().is_none() {
            let wanted = Wanted::from(operator_new(Wanted::SIZE as u32));
            if !wanted.is_null() {
                let scanner = wanted.police_scanner();
                scanner.temp_sound().physical_entity().write(GPtr::NULL);
                scanner.vtable().write(VTABLE_POLICE_SCANNER_AUDIO_ENTITY);
            }
            self.wanted().set(wanted);
        }
        self.wanted().get().initialise();
        if self.ped_clothes_desc().read().is_null() {
            let desc = operator_new(CLOTHES_DESC_SIZE);
            let desc = if desc.is_null() { desc } else { clothes_desc_ctor(desc) };
            self.ped_clothes_desc().write(desc);
        }
        clothes_desc_initialise(self.ped_clothes_desc().read());
    }
}

// --- hook list (generated) ---

pub const HOOKS: &[HookReg] = &[
    HOOK_PLAYER_INFO_IS_PLAYER_IN_REMOTE_MODE,
    HOOK_PLAYER_INFO_GET_SPEED,
    HOOK_PLAYER_INFO_GET_POS,
    HOOK_PLAYER_INFO_IS_RESTARTING_AFTER_DEATH,
    HOOK_PLAYER_INFO_IS_RESTARTING_AFTER_ARREST,
    HOOK_PLAYER_INFO_IS_RESTARTING_AFTER_MISSION_FAILED,
    HOOK_PLAYER_INFO_ADD_HEALTH,
    HOOK_PLAYER_INFO_EVALUATE_CAR_POSITION,
    HOOK_PLAYER_INFO_SET_LAST_TARGET_VEHICLE,
    HOOK_PLAYER_PED_DATA_SET_INITIAL_STATE,
    HOOK_PLAYER_INFO_DELETE_PLAYER_SKIN,
    HOOK_PLAYER_PED_DATA_CONSTRUCTOR,
    HOOK_PLAYER_INFO_CONSTRUCTOR,
    HOOK_PLAYER_INFO_LOAD_PLAYER_SKIN,
    HOOK_PLAYER_INFO_SET_PLAYER_SKIN,
    HOOK_PLAYER_INFO_STREAM_PARACHUTE_WEAPON,
    HOOK_PLAYER_PED_DATA_ALLOCATE_DATA,
];
