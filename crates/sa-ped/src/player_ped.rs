//! `CPlayerPed` small helpers. Ported from the 1.0 US bytes (gta-reversed `PlayerPed.cpp` and
//! `docs/re/specs/PED/CPlayerPed*.md` as reading aids).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::view::{Array, Field, OrNull, View};
use sa_core::{hook, orig};
use sa_world::views::{Ped, VehicleFlags2, VehicleKind};
use sa_world::world::cworld::in_vehicle;

use crate::players::players;
use crate::views::{PlayerFlags, PlayerInfo, PlayerPed, Wanted};

use crate::common::*;
use sa_world::views::PedFlags3;
use sa_world::views::PedFlags;
use sa_core::views::EntityFlags;
use sa_core::views::Entity;
use sa_world::views::PedFlags4;
use sa_world::world::gamelogic::GAME_STATE;

sa_core::globals! {
    list GLOBALS;
    /// The group members' "never leave" flags `MakePlayerGroupDisappear` saves
    pub static GROUP_MEMBER_FLAGS @ 0xC0BC08: [u8; 7] = [0; 7];
    pub static SPRINT_THRESHOLD @ 0x8D2458: f32 = 5.0;
    /// One `SprintSet` per sprint type: on foot, on a BMX, swimming, under water
    pub static SPRINT_SETS @ 0x8D2460: [[f32; 8]; 4] = [
        [4.0, 0.7, 0.2, 5.0, 10.0, 1.0, 0.5, 0.3],
        [4.0, 0.7, 0.2, 5.0, 10.0, 0.0, 0.4, 1.0],
        [4.0, 0.7, 0.2, 5.0, 10.0, 1.0, 0.3, 0.3],
        [4.0, 0.7, 0.2, 5.0, 10.0, 0.0, 0.0, 1.0],
    ];
    /// `GetWeaponRadiusOnScreen` tuning: shotgun factor, accuracy factor, range numerator
    pub static RADIUS_SHOTGUN @ 0x8D24E0: f32 = 1.0;
    pub static RADIUS_ACC @ 0x8D24E4: f32 = 0.5;
    pub static RADIUS_RANGE @ 0x8D24E8: f32 = 15.0;
    /// `gPlayIdlesAnimBlockIndex`
    pub(crate) static PLAYIDLES_BLOCK @ 0xC0BC10: i32 = 0;
}

/// `CCamera TheCamera`
const THE_CAMERA: usize = 0xB6F028;

// gta-reversed keeps the sprint table as a local constexpr with unnamed fields, so this view is written here,
// with the names `ControlButtonSprint` gives the fields by what it does with them.
sa_core::view!(pub struct SprintSet, size 0x20);

impl SprintSet {
    pub fn tap_boost(self) -> Field<f32> {
        self.field(0)
    }

    pub fn hold_decay(self) -> Field<f32> {
        self.field(4)
    }

    pub fn idle_decay(self) -> Field<f32> {
        self.field(8)
    }

    pub fn threshold(self) -> Field<f32> {
        self.field(0xC)
    }

    pub fn max_speed(self) -> Field<f32> {
        self.field(0x10)
    }

    pub fn energy_rate_below_threshold(self) -> Field<f32> {
        self.field(0x14)
    }

    pub fn energy_rate_above_threshold(self) -> Field<f32> {
        self.field(0x18)
    }

    pub fn results_factor(self) -> Field<f32> {
        self.field(0x1C)
    }
}

/// The parameters of a sprint type, indexed as the original does (no bounds test).
pub fn sprint_set(sprint_type: i32) -> SprintSet {
    SPRINT_SETS.place::<Array<SprintSet, 4>>().at(sprint_type as usize)
}

pub use crate::bindings::get_weapon_skill_type_call as ped_get_weapon_skill;
pub use sa_input::bindings::get_pad;
pub use sa_core::bindings::tm_get_task_secondary as get_task_secondary;
pub use sa_world::bindings::world_add;
pub use sa_world::bindings::world_remove;
pub use sa_world::bindings::camera_clear_player_weapon_mode;
pub use sa_world::bindings::event_group_get_event_of_type as get_event_of_type;
pub use sa_world::bindings::get_task_jet_pack;
pub use sa_world::bindings::is_coop_game_going_on;
pub use crate::bindings::make_changes_for_new_weapon;
pub use sa_world::bindings::membership_get_member as group_get_member;
pub use sa_world::bindings::ped_groups_are_in_same_group as are_in_same_group;
pub use sa_world::bindings::physical_get_lighting_total as get_lighting_total;
pub use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
pub use sa_world::bindings::tm_find_active_task_by_type as find_active_task_by_type;
pub use crate::bindings::tell_group_to_start_following_player;
pub use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
pub use sa_world::bindings::clear_cross_hair;
pub use crate::bindings::ped_get_weapon_skill as ped_get_weapon_skill_current;
pub use crate::bindings::ped_is_ped_in_control as ped_is_in_control;
pub use sa_world::bindings::max_f;
orig! {
    /// `CWeapon::CanBeUsedFor2Player()` (0x73DEF0)
    pub fn weapon_can_be_used_for_2_player(w: GPtr<u8>) -> u8 = thiscall 0x73DEF0 => unported;
    /// scalar deleting destructor (vtable slot 0)
    pub fn entity_vdelete(e: GPtr<u8>, flag: i32) = thiscall vslot 0x0 => unported;
    /// `CPlayerPed::PlayerWantsToAttack` (0x60CC50)
    pub fn player_wants_to_attack(p: GPtr<u8>) = thiscall 0x60CC50 => unported;
    /// `CTask::GetTaskType` (vtable slot 0x10)
    pub fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

fn pdata(p: GPtr<u8>) -> GPtr<u8> {
    rd::<GPtr<u8>>(p, 0x480)
}

#[hook]
impl PlayerPed {
    /// The player's wanted record; null without player data, and the original reads through it regardless.
    fn wanted(self) -> Wanted {
        self.player_data().read().map(|data| data.wanted().get()).or_null()
    }

    #[hook(addr = 0x41BE60, conv = thiscall, name = "CPlayerPed::GetWantedLevel", expect = "E9 9B 14 15 01", this = "CPlayerPed")]
    pub fn get_wanted_level(self) -> i32 {
        self.wanted().level().read()
    }

    #[hook(addr = 0x609F10, conv = thiscall, name = "CPlayerPed::SetWantedLevel", expect = "8B 81 80 04 00 00", this = "CPlayerPed")]
    pub fn set_wanted_level(self, level: i32) {
        self.wanted().set_wanted_level(level);
    }

    #[hook(addr = 0x609F30, conv = thiscall, name = "CPlayerPed::SetWantedLevelNoDrop", expect = "8B 81 80 04 00 00", this = "CPlayerPed")]
    pub fn set_wanted_level_no_drop(self, level: i32) {
        self.wanted().set_wanted_level_no_drop(level);
    }

    #[hook(addr = 0x609F50, conv = thiscall, name = "CPlayerPed::CheatWantedLevel", expect = "8B 81 80 04 00 00", this = "CPlayerPed")]
    pub fn cheat_wanted_level(self, level: i32) {
        self.wanted().cheat_wanted_level(level);
    }

    /// On foot always; in a vehicle only on a bike or in a vehicle flagged as targettable.
    #[hook(addr = 0x609D90, conv = cdecl, name = "CPlayerPed::PedCanBeTargettedVehicleWise", expect = "8B 44 24 04 8B 88 6C 04 00 00")]
    pub fn ped_can_be_targetted_vehicle_wise(ped: Ped) -> u8 {
        if !in_vehicle(ped) {
            return 1;
        }
        let Some(vehicle) = ped.vehicle().read() else {
            return 0;
        };
        (vehicle.kind().read() == VehicleKind::Bike || vehicle.vehicle_flags2().read().contains(VehicleFlags2::VEHICLE_CAN_BE_TARGETTED)) as u8
    }

    #[hook(addr = 0x609EF0, conv = thiscall, name = "CPlayerPed::Busted", expect = "8B 81 80 04 00 00", this = "CPlayerPed")]
    pub fn busted(self) {
        self.wanted().chaos_level().write(0);
    }

    #[hook(addr = 0x609FF0, conv = thiscall, name = "CPlayerPed::GetPlayerInfoForThisPlayerPed", expect = "33 C0 BA 98 CD B7 00", this = "CPlayerPed")]
    pub fn get_player_info_for_this_player_ped(self) -> Option<PlayerInfo> {
        players().iter().find(|player| player.ped().get() == self)
    }

    /// Ends a running adrenaline effect and gives time its normal speed back.
    #[hook(addr = 0x60A070, conv = thiscall, name = "CPlayerPed::ClearAdrenaline", expect = "8B 81 80 04 00 00", this = "CPlayerPed")]
    pub fn clear_adrenaline(self) {
        let data = self.player_data().get();
        if data.flags().read().contains(PlayerFlags::ADRENALINE) && data.adrenaline_end_time().read() != 0 {
            data.adrenaline_end_time().write(0);
            sa_core::timer::TIME_SCALE.set(1.0);
        }
    }
}

/// The ped stat's temper rises by one up to 0x34; past that, with `annoyed`, up to 0x37 and then back to 0x2E.
#[hook(addr = 0x60A040, conv = thiscall, name = "CPlayerPed::AnnoyPlayerPed", expect = "8B 89 9C 05 00 00", this = "CPlayerPed")]
pub fn annoy_player_ped(this: GPtr<u8>, annoyed: u32) {
    let player_ped = PlayerPed::from(this);
    let st = player_ped.stats().read();
    let t = rd::<i8>(st, 0x25);
    if t < 0x34 {
        wr::<i8>(st, 0x25, t.wrapping_add(1));
    } else if annoyed as u8 != 0 {
        if t < 0x37 {
            wr::<i8>(st, 0x25, t.wrapping_add(1));
        } else {
            wr::<i8>(st, 0x25, 0x2E);
        }
    }
}

/// `CPlayerPed::GetPadFromPlayer` (0x609560): `CPad::GetPad(0/1)` for player types 0/1, else null.
#[hook(addr = 0x609560, conv = thiscall, name = "CPlayerPed::GetPadFromPlayer", expect = "8B 81 98 05 00 00", this = "CPlayerPed")]
pub fn get_pad_from_player(this: GPtr<u8>) -> GPtr<u8> {
    let player_ped = PlayerPed::from(this);
    match player_ped.ped_type().read() {
        0 => get_pad(0),
        1 => get_pad(1),
        _ => GPtr::NULL,
    }
}

/// `CPlayerPed::CanPlayerStartMission` (0x609590, AL)
#[hook(addr = 0x609590, conv = thiscall, name = "CPlayerPed::CanPlayerStartMission", expect = "A0 B0 A8 96 00", this = "CPlayerPed")]
pub fn can_player_start_mission(this: GPtr<u8>) -> u8 {
    let player_ped = PlayerPed::from(this);
    if GAME_STATE.get() != 0 || is_coop_game_going_on() != 0 {
        return 0;
    }
    if ped_is_in_control(this) == 0 && player_ped.ped_state().read() != 0x32 {
        return 0;
    }
    let intel = player_ped.intelligence().read();
    if rd::<u32>(intel, 4) != 0 || rd::<u32>(intel, 0xC) != 0 {
        return 0;
    }
    let t = rd::<GPtr<u8>>(intel, 0x10);
    if !t.is_null() && task_get_type(t) != 0x2C5 {
        return 0;
    }
    if !get_task_secondary(player_ped.intelligence().read().byte_add(4), 0).is_null() {
        return 0;
    }
    if ((crate::common::ped_is_alive(this) as u8) as u32) as u8 == 0 {
        return 0;
    }
    get_event_of_type(player_ped.intelligence().read().byte_add(0x68), 0x20).is_null() as u8
}

/// `CPlayerPed::ClearWeaponTarget` (0x609C80): players drop the weapon target (+0x71C, reference cleaned),
/// clear the camera weapon mode and their cross hair.
#[hook(addr = 0x609C80, conv = thiscall, name = "CPlayerPed::ClearWeaponTarget", expect = "57 8B F9 90 E9 13 E3 DF FF", this = "CPlayerPed")]
pub fn clear_weapon_target(this: GPtr<u8>) {
    let player_ped = PlayerPed::from(this);
    if !matches!(player_ped.ped_type().read(), 0 | 1) {
        return;
    }
    let r: GPtr<GPtr<u8>> = this.byte_add(0x71C).cast();
    let e = r.read();
    if !e.is_null() {
        clean_up_old_reference(e.into(), r.cast::<u8>());
    }
    r.write(GPtr::NULL);
    camera_clear_player_weapon_mode(g::<u8>(THE_CAMERA));
    clear_cross_hair(player_ped.ped_type().read() as u32);
}

/// `CPlayerPed::Clear3rdPersonMouseTarget` (0x609ED0)
#[hook(addr = 0x609ED0, conv = thiscall, name = "CPlayerPed::Clear3rdPersonMouseTarget", expect = "56 8D B1 9C 07 00 00", this = "CPlayerPed")]
pub fn clear_3rd_person_mouse_target(this: GPtr<u8>) {
    let r: GPtr<GPtr<u8>> = this.byte_add(0x79C).cast();
    let e = r.read();
    if !e.is_null() {
        clean_up_old_reference(e.into(), r.cast::<u8>());
        r.write(GPtr::NULL);
    }
}

/// `CPlayerPed::DoStuffToGoOnFire` (0x60A020): state 0xC clears the camera weapon mode (tail call).
#[hook(addr = 0x60A020, conv = thiscall, name = "CPlayerPed::DoStuffToGoOnFire", expect = "83 B9 30 05 00 00 0C", this = "CPlayerPed")]
pub fn do_stuff_to_go_on_fire(this: GPtr<u8>) {
    let player_ped = PlayerPed::from(this);
    if player_ped.ped_state().read() == 0xC {
        camera_clear_player_weapon_mode(g::<u8>(THE_CAMERA));
    }
}

fn group_membership(this: GPtr<u8>) -> GPtr<u8> {
    let grp = rd::<i32>(pdata(this), 0x38);
    g::<u8>(0xC09928).byte_add((grp as isize).wrapping_mul(0x2D4))
}

/// `CPlayerPed::MakePlayerGroupDisappear` (0x60A440): hides the 7 non-mission members (entity flags
/// +0x1C bits 0 and 7 cleared) and saves/sets their +0x474 bit 14.
#[hook(addr = 0x60A440, conv = thiscall, name = "CPlayerPed::MakePlayerGroupDisappear", expect = "56 57 8B F9 33 F6", this = "CPlayerPed")]
pub fn make_player_group_disappear(this: GPtr<u8>) {
    for i in 0..7 {
        let m = group_get_member(group_membership(this), i);
        if m.is_null() || Ped::from(m).created_by().read() == 2 {
            continue;
        }
        Ped::from(m).flags().write(EntityFlags::from_bits_retain(Ped::from(m).flags().read().bits() & 0xFFFF_FF7E));
        let f = Ped::from(m).ped_flags3().read().bits();
        GROUP_MEMBER_FLAGS.ptr().cast::<u8>().byte_add(i as isize).write(((f >> 14) & 1) as u8);
        Ped::from(m).ped_flags3().write(PedFlags3::from_bits_retain(Ped::from(m).ped_flags3().read().bits() | 0x4000));
    }
}

/// `CPlayerPed::MakePlayerGroupReappear` (0x60A4B0)
#[hook(addr = 0x60A4B0, conv = thiscall, name = "CPlayerPed::MakePlayerGroupReappear", expect = "56 57 8B F9 33 F6", this = "CPlayerPed")]
pub fn make_player_group_reappear(this: GPtr<u8>) {
    for i in 0..7 {
        let m = group_get_member(group_membership(this), i);
        if m.is_null() || Ped::from(m).created_by().read() == 2 {
            continue;
        }
        let mut f = Ped::from(m).flags().read().bits() | 0x80;
        Ped::from(m).flags().write(EntityFlags::from_bits_retain(f));
        if Ped::from(m).ped_flags().read().bits() & 0x100 == 0 {
            f |= 1;
            Ped::from(m).flags().write(EntityFlags::from_bits_retain(f));
        }
        let s = u32::from(GROUP_MEMBER_FLAGS.ptr().cast::<u8>().byte_add(i as isize).read());
        let v = Ped::from(m).ped_flags3().read().bits();
        Ped::from(m).ped_flags3().write(PedFlags3::from_bits_retain((((s << 14) ^ v) & 0x4000) ^ v));
    }
}

/// `CPlayerPed::DoesPlayerWantNewWeapon(eWeaponType, bool)` (0x609710, `ret 8`, AL)
#[hook(addr = 0x609710, conv = thiscall, name = "CPlayerPed::DoesPlayerWantNewWeapon", expect = "53 55 56 57 8B F9", this = "CPlayerPed")]
pub fn does_player_want_new_weapon(this: GPtr<u8>, ty: i32, in_vehicle: u32) -> u8 {
    let player_ped = PlayerPed::from(this);
    match player_ped.ped_type().read() {
        0 => {
            get_pad(0);
        }
        1 => {
            get_pad(1);
        }
        _ => {}
    }
    let slot = rd::<i32>(get_weapon_info(ty, 1), 0x14);
    let cur = rd::<i32>(this, 0x5A0 + (slot as isize).wrapping_mul(0x1C));
    if cur == ty || cur == 0 {
        return 1;
    }
    if in_vehicle as u8 != 0 {
        return 0;
    }
    let active = || i32::from(player_ped.active_weapon_slot().read());
    if !get_task_jet_pack(player_ped.intelligence().read()).is_null() && active() == slot {
        let flag = || {
            let sk = (ped_get_weapon_skill(this, cur) as i32) as u8;
            (rd::<u32>(get_weapon_info(cur, i32::from(sk) as u8), 0x18) >> 1) & 1
        };
        if flag() != 0 && flag() == 0 {
            return 0;
        }
    }
    let s = player_ped.ped_state().read();
    if (s == 0x10 || s == 0x16) && slot == active() {
        return 0;
    }
    1
}

/// `CPlayerPed::PickWeaponAllowedFor2Player` (0x609800): resets the chosen slot (+0x20) to 0 when its
/// weapon cannot be used in 2-player mode.
#[hook(addr = 0x609800, conv = thiscall, name = "CPlayerPed::PickWeaponAllowedFor2Player", expect = "56 8B F1 8B 86 80 04 00 00", this = "CPlayerPed")]
pub fn pick_weapon_allowed_for_2_player(this: GPtr<u8>) {
    let s = i32::from(rd::<i8>(pdata(this), 0x20));
    let r = weapon_can_be_used_for_2_player(this.byte_add(0x5A0 + (s as isize).wrapping_mul(0x1C)));
    if r == 0 {
        wr::<u8>(pdata(this), 0x20, r);
    }
}

/// `CPlayerPed::FindTargetPriority(CEntity*)` (0x609DE0, `ret 4`, ST0): vehicles 0.1; objects 0.1 for
/// object types 2/6, else 0; peds 0.1 (0.25 mission, 0.06 type 8, 0.05 same group), 0.8 with an active
/// task 0x3E8/0x44D, and 1.0 with +0x470 bit 29; other types 0.1.
#[hook(addr = 0x609DE0, conv = thiscall, name = "CPlayerPed::FindTargetPriority", expect = "51 56 8B 74 24 0C", this = "CPlayerPed")]
pub fn find_target_priority(this: GPtr<u8>, e: GPtr<u8>) -> X87 {
    let entity = Entity::from(e);
    let mut local: f32 = f32::from_bits(0x3DCC_CCCD);
    match entity.info().kind().get() {
        2 => x(f32::from_bits(0x3DCC_CCCD)),
        4 => {
            let t = rd::<u8>(e, 0x13C);
            if t == 2 || t == 6 { x(local) } else { x(0.0) }
        }
        3 => {
            if rd::<u8>(e, 0x484) == 2 {
                local = 0.25;
            }
            if rd::<i32>(e, 0x598) == 8 {
                local = f32::from_bits(0x3D75_C28F);
            }
            if are_in_same_group(this, e) != 0 {
                local = f32::from_bits(0x3D4C_CCCD);
            }
            let tm = || rd::<GPtr<u8>>(e, 0x47C).byte_add(4);
            let v = if !find_active_task_by_type(tm(), 0x3E8).is_null() || !find_active_task_by_type(tm(), 0x44D).is_null() {
                x(f32::from_bits(0x3F4C_CCCD))
            } else {
                x(local)
            };
            if rd::<u32>(e, 0x470) & 0x2000_0000 != 0 { x(1.0) } else { v }
        }
        _ => x(local),
    }
}

/// `CPlayerPed::CanIKReachThisTarget(CVector target, CWeapon*, bool)` (0x609F80, `ret 0x14`, AL): true for
/// weapons with info flag bit 1; else true unless the horizontal distance (x87 sqrt) is below the height
/// of the ped's matrix above the target.
#[hook(addr = 0x609F80, conv = thiscall, name = "CPlayerPed::CanIKReachThisTarget", expect = "8B 44 24 10 56", this = "CPlayerPed")]
pub fn can_ik_reach_this_target(this: GPtr<u8>, tx: f32, ty: f32, tz: f32, w: GPtr<u8>, _b: u32) -> u8 {
    let player_ped = PlayerPed::from(this);
    let t = rd::<i32>(w, 0);
    let sk = (ped_get_weapon_skill(this, t) as i32) as u8;
    if (rd::<u32>(get_weapon_info(t, i32::from(sk) as u8), 0x18) >> 1) & 1 != 0 {
        return 1;
    }
    let m = player_ped.matrix().get();
    let dy = x(ty).fsub_m(m.pos().y().read());
    let dx = x(tx).fsub_m(m.pos().x().read());
    let dz = x(m.pos().z().read()).fsub_m(tz);
    let d = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
    if d.fcom(dz).test_parity(5) { 1 } else { 0 }
}

/// `CPlayerPed::ResetSprintEnergy` (0x60A530, entry `push esi; nop; jmp 0x406B3E`). The no-CD protection reads
/// this entry as data (`sbb ebx, [0x60A533]` at 0x4037BC): redirected through sa-hook's key cells (INF-20).
#[hook(addr = 0x60A530, conv = thiscall, name = "CPlayerPed::ResetSprintEnergy", expect = "56 90 E9 07 C6 DF FF",
       this = "CPlayerPed", route = "split", hazards = "none", recs = "intro",
       note = "reached by the intro's LOAD_CUTSCENE (CCutsceneMgr::LoadCutsceneData_preload)")]
pub fn reset_sprint_energy(this: GPtr<u8>) {
    let d = pdata(this);
    wr::<f32>(d, 0x18, X87::from_f64_exact(get_fat_and_muscle_modifier(7)).to_f32());
}

/// `CPlayerPed::HandleSprintEnergy(bool sprint, float rate)` (0x60A550, `ret 8`, AL)
#[hook(addr = 0x60A550, conv = thiscall, name = "CPlayerPed::HandleSprintEnergy", expect = "8A 44 24 04 84 C0", this = "CPlayerPed")]
pub fn handle_sprint_energy(this: GPtr<u8>, sprint: u32, rate: f32) -> u8 {
    if sprint as u8 != 0 {
        let focus = usize::from(g::<u8>(PLAYER_IN_FOCUS).read());
        if g::<u8>(0xB7CEE4 + focus * PLAYER_INFO_SIZE).read() != 0 {
            return 1;
        }
        let d = pdata(this);
        if rd::<u8>(d, 0x34) & 2 != 0 {
            return 1;
        }
        if !x(rate).fcom(x(0.0)).test_parity(0x44) {
            return 1;
        }
        let e = rd::<f32>(d, 0x18);
        if x(e).fcom(x(f32::from_bits(0xC316_0000))).test_any(0x41) {
            return 0;
        }
        let v = x(rd::<f32>(d, 0x18)).fsub(x(sa_core::timer::TIME_STEP.get()).fmul_m(rate)).to_f32();
        wr::<f32>(d, 0x18, X87::from_f64_exact(max_f(-150.0, v).to_f64()).to_f32());
        return 1;
    }
    let m = X87::from_f64_exact(get_fat_and_muscle_modifier(7));
    if m.fcom(x(rd::<f32>(pdata(this), 0x18))).test_any(0x41) {
        return 0;
    }
    let d = pdata(this);
    let v = x(sa_core::timer::TIME_STEP.get()).fmul_m(rate).fmul_m(0.5).fadd_m(rd::<f32>(d, 0x18));
    wr::<f32>(d, 0x18, v.to_f32());
    0
}

/// `CPlayerPed::ResetPlayerBreath` (0x60A8A0)
#[hook(addr = 0x60A8A0, conv = thiscall, name = "CPlayerPed::ResetPlayerBreath", expect = "56 57 8B F1 8B BE 80 04 00 00", this = "CPlayerPed")]
pub fn reset_player_breath(this: GPtr<u8>) {
    let d = pdata(this);
    wr::<f32>(d, 0x44, X87::from_f64_exact(get_fat_and_muscle_modifier(8)).to_f32());
    let d = pdata(this);
    wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) & 0xFFFF_FF7F);
}

fn player_slot(id: i32) -> GPtr<GPtr<u8>> {
    g::<GPtr<u8>>(PLAYERS).byte_add((id as isize).wrapping_mul(PLAYER_INFO_SIZE as isize))
}

/// `CPlayerPed::RemovePlayerPed(int32)` (0x6094A0, cdecl): a driving player's vehicle becomes abandoned
/// (status 3, +0x49C = 0, +0x4A0 = 0.1); the ped is removed from the world and deleted.
#[hook(addr = 0x6094A0, conv = cdecl, name = "CPlayerPed::RemovePlayerPed", expect = "56 8B 74 24 08")]
pub fn remove_player_ped(id: i32) {
    let s = player_slot(id);
    let p = s.read();
    if p.is_null() {
        return;
    }
    let v = rd::<GPtr<u8>>(p, 0x58C);
    if !v.is_null() && rd::<GPtr<u8>>(v, 0x460) == p {
        wr::<u8>(v, 0x36, (rd::<u8>(v, 0x36) & 7) | 0x18);
        wr::<u32>(rd::<GPtr<u8>>(p, 0x58C), 0x49C, 0);
        wr::<u32>(rd::<GPtr<u8>>(p, 0x58C), 0x4A0, 0x3DCC_CCCD);
    }
    world_remove(s.read());
    let p = s.read();
    if !p.is_null() {
        entity_vdelete(p, 1);
    }
    s.write(GPtr::NULL);
}

/// `CPlayerPed::DeactivatePlayerPed(int32)` (0x609520): tail call `CWorld::Remove(Players[id].ped)`.
#[hook(addr = 0x609520, conv = cdecl, name = "CPlayerPed::DeactivatePlayerPed", expect = "8B 44 24 04 69 C0 90 01 00 00")]
pub fn deactivate_player_ped(id: i32) {
    world_remove(player_slot(id).read());
}

/// `CPlayerPed::ReactivatePlayerPed(int32)` (0x609540): tail call `CWorld::Add(Players[id].ped)`.
#[hook(addr = 0x609540, conv = cdecl, name = "CPlayerPed::ReactivatePlayerPed", expect = "8B 44 24 04 69 C0 90 01 00 00")]
pub fn reactivate_player_ped(id: i32) {
    world_add(player_slot(id).read());
}

/// `CPlayerPed::IsHidden` (0x609620, EAX): on foot and the lighting total at most 0.05.
#[hook(addr = 0x609620, conv = thiscall, name = "CPlayerPed::IsHidden", expect = "8B 81 6C 04 00 00", this = "CPlayerPed")]
pub fn is_hidden(this: GPtr<u8>) -> u32 {
    let player_ped = PlayerPed::from(this);
    if player_ped.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
        return 0;
    }
    let l = X87::from_f64_exact(get_lighting_total(this));
    (!l.fcom(x(f32::from_bits(0x3D4C_CCCD))).test_parity(0x41)) as u32
}

/// `CPlayerPed::GetWeaponRadiusOnScreen` (0x609CD0, ST0): 0 for melee; `0.5 / accuracy` times 1.0
/// ([0x8D24E0]) for the shotguns (0x19..0x1B), else times `min(15 / range, 1)` and `0.5 * pd+0x2C + 1`
/// (halved while ducking-aim flag +0x46C bit 26); at least 0.2.
#[hook(addr = 0x609CD0, conv = thiscall, name = "CPlayerPed::GetWeaponRadiusOnScreen", expect = "56 8B F1 0F BE 86 18 07 00 00", this = "CPlayerPed")]
pub fn get_weapon_radius_on_screen(this: GPtr<u8>) -> X87 {
    let player_ped = PlayerPed::from(this);
    let w = rd::<i32>(this, 0x5A0 + isize::from(player_ped.active_weapon_slot().read()) * 0x1C);
    let sk = (ped_get_weapon_skill_current(this) as u32) as u8;
    let info = get_weapon_info(w, i32::from(sk) as u8);
    let a = x(0.5).fdiv(x(rd::<f32>(info, 0x38)));
    if rd::<u32>(info, 0) == 0 {
        return x(0.0);
    }
    let mut v = if (0x19..=0x1B).contains(&w) {
        a.fmul_m(RADIUS_SHOTGUN.get())
    } else {
        let mut r = x(RADIUS_RANGE.get()).fdiv(x(rd::<f32>(info, 8)));
        if !x(1.0).fcom(r).test_parity(5) {
            r = x(1.0);
        }
        let t = x(RADIUS_ACC.get()).fmul_m(rd::<f32>(pdata(this), 0x2C)).fadd_m(1.0);
        let mut v = t.fmul(r.fmul(a));
        if player_ped.ped_flags().read().contains(PedFlags::IS_DUCKING) {
            v = v.fmul_m(0.5);
        }
        v
    };
    if !v.fcom(x(f32::from_bits(0x3E4C_CCCD))).test_parity(5) {
        v = x(f32::from_bits(0x3E4C_CCCD));
    }
    v
}

/// `CPlayerPed::ForceGroupToAlwaysFollow(bool)` (0x60C7C0, `ret 4`)
#[hook(addr = 0x60C7C0, conv = thiscall, name = "CPlayerPed::ForceGroupToAlwaysFollow", expect = "8A 44 24 04 84 C0", this = "CPlayerPed")]
pub fn force_group_to_always_follow(this: GPtr<u8>, b: u32) {
    let d = pdata(this);
    if b as u8 != 0 {
        wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) | 0x200);
        tell_group_to_start_following_player(this, 1, 0, 1);
    } else {
        wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) & 0xFFFF_FDFF);
    }
}

/// `CPlayerPed::ForceGroupToNeverFollow(bool)` (0x60C800, `ret 4`)
#[hook(addr = 0x60C800, conv = thiscall, name = "CPlayerPed::ForceGroupToNeverFollow", expect = "8A 44 24 04 84 C0", this = "CPlayerPed")]
pub fn force_group_to_never_follow(this: GPtr<u8>, b: u32) {
    let d = pdata(this);
    if b as u8 != 0 {
        wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) | 0x400);
        tell_group_to_start_following_player(this, 0, 0, 1);
    } else {
        wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) & 0xFFFF_FBFF);
    }
}

/// `CPlayerPed::MakeChangesForNewWeapon(int32 slot)` (0x60D000, `ret 4`): tail call with the slot's weapon
/// type unless -1.
#[hook(addr = 0x60D000, conv = thiscall, name = "CPlayerPed::MakeChangesForNewWeapon-BySlot", expect = "8B 44 24 04 83 F8 FF", this = "CPlayerPed")]
pub fn make_changes_for_new_weapon_by_slot(this: GPtr<u8>, slot: i32) {
    if slot != -1 {
        make_changes_for_new_weapon(this, rd::<i32>(this, 0x5A0 + (slot as isize).wrapping_mul(0x1C)));
    }
}

/// `CPlayerPed::PlayerHasJustAttackedSomeone` (0x60D5A0): `jmp CPlayerPed::PlayerWantsToAttack`.
#[hook(addr = 0x60D5A0, conv = thiscall, name = "CPlayerPed::PlayerHasJustAttackedSomeone", expect = "E9 AB F6 FF FF 90", this = "CPlayerPed")]
pub fn player_has_just_attacked_someone(this: GPtr<u8>) {
    player_wants_to_attack(this);
}

// --- hook list (generated) ---

use crate::bindings::ped_speech_initialise;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::membership_set_leader as group_membership_set_leader;
use sa_core::bindings::ped_group_process;
use sa_world::bindings::ped_groups_add_group;
use sa_world::bindings::ped_set_ped_state;
use sa_world::bindings::player_ped_set_initial_state;
use crate::bindings::ped_ctor;
use crate::bindings::ped_set_model_index;
use sa_core::bindings::get_animation_block_index;
use sa_world::bindings::group_intel_set_default_task_allocator_type;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
orig! {
    /// `CPlayerPedData::AllocateData()` (0x571880)
    fn player_ped_data_allocate_data(d: GPtr<u8>) = thiscall 0x571880 => unported;
}

/// `CPlayerPed` vtable (0x86D168).
const PLAYER_PED_VTABLE: u32 = 0x86D168;
/// `CWorld::Players[0].m_PlayerData` (0x190-byte `CPlayerInfo`)
const PLAYER0_DATA: u32 = 0xB7CD9C;
/// `CPedGroups::ms_groups` (0x2D4 each)
const PED_GROUPS: u32 = 0xC09920;

/// `CPlayerPed::CPlayerPed(int32 playerId, bool groupCreated)` (0x60D5B0, thiscall, `ret 8`; catalogue
/// name `CPlayerPed`, `FUN_0060d5b0`): `CPed(0)`, vtable 0x86D168, player data +0x480 =
/// `&Players[playerId].m_PlayerData` (`AllocateData`), `SetModelIndex(0)`, `SetInitialState(groupCreated)`,
/// +0x71C cleaned up (`CleanUpOldReference` when set) and cleared, `SetPedState(1)`, the "playidles" block
/// index into 0xC0BC10. Without `groupCreated`: a new group (`CPedGroups::AddGroup`) into data +0x38,
/// its intelligence's default task allocator 5, its byte +0x2D0 = 1, the ped its leader, `Process()`,
/// and data flags +0x34 bits 8, 9, 10 cleared one by one (every access re-reads +0x480 and +0x38). The
/// fat-and-muscle modifier 9 (ST0) into +0x544 and +0x540, +0x72D / +0x72E = 15, +0x79C / +0x7A0 = 0, the
/// speech entity (+0x294) initialised, intelligence +0xC8 = 30.0 and +0xC4 = 2, flags +0x478 bit 21 =
/// `groupCreated` bit 0. Returns `this`.
#[hook(addr = 0x60d5b0, conv = thiscall, name = "CPlayerPed", expect = "6A FF 68 58 ED 83 00",
       route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "the CPlayerPed constructor (one-time: creates the player's group and data)")]
pub fn player_ped_ctor(this: GPtr<u8>, player_id: i32, group_created: u32) -> GPtr<u8> {
    let player_ped = PlayerPed::from(this);
    ped_ctor(this, 0);
    let data = PLAYER0_DATA.wrapping_add((player_id as u32).wrapping_mul(0x190));
    player_ped.vtable().write(PLAYER_PED_VTABLE);
    player_ped.player_data().bits().write(data);
    player_ped_data_allocate_data(GPtr::from_addr(data as usize));
    ped_set_model_index(this, 0);
    player_ped_set_initial_state(this, group_created);
    let r = GPtr::<u8>::from(player_ped.targeted_object().read());
    if !r.is_null() {
        entity_clean_up_old_reference(r.into(), this.byte_add(0x71C));
    }
    player_ped.targeted_object().clear();
    ped_set_ped_state(this, 1);
    PLAYIDLES_BLOCK.set(get_animation_block_index(sa_core::options::player_idles_block_name()));
    if group_created as u8 == 0 {
        let d = player_ped.player_data().get();
        d.player_group().write((ped_groups_add_group() as i32) as u32);
        let grp = |p: GPtr<u8>| -> u32 {
            PED_GROUPS.wrapping_add(rd::<u32>(rd::<GPtr<u8>>(p, 0x480), 0x38).wrapping_mul(0x2D4))
        };
        group_intel_set_default_task_allocator_type(GPtr::from_addr(grp(this) as usize + 0x30), 5);
        g::<u8>(grp(this) as usize + 0x2D0).write(1);
        group_membership_set_leader(GPtr::from_addr(grp(this) as usize + 8), this);
        ped_group_process(GPtr::from_addr(grp(this) as usize));
        for bit in [0x100u32, 0x200, 0x400] {
            let d = GPtr::<u8>::from(player_ped.player_data().read());
            wr::<u32>(d, 0x34, rd::<u32>(d, 0x34) & !bit);
        }
    }
    let m = stats_get_fat_and_muscle_modifier(9) as f32;
    player_ped.max_health().write(m);
    player_ped.health().write(m);
    player_ped.fighting_style().write(0xF);
    player_ped.allowed_attack_moves().write(0xf);
    player_ped.p3rd_person_mouse_target().clear();
    player_ped.field_7_a0().write(0);
    ped_speech_initialise(this.byte_add(0x294), this);
    let intel = player_ped.intelligence().read();
    wr::<u32>(intel, 0xC8, 0x41F0_0000);
    wr::<u32>(intel, 0xC4, 2);
    let f = player_ped.ped_flags4().read().bits();
    player_ped.ped_flags4().write(PedFlags4::from_bits_retain(f ^ (((group_created & 0xFF) << 21 ^ f) & 0x20_0000)));
    this
}

pub const HOOKS: &[HookReg] = &[
    HOOK_PLAYER_PED_CTOR,
    HOOK_PLAYER_PED_GET_WANTED_LEVEL,
    HOOK_PLAYER_PED_SET_WANTED_LEVEL,
    HOOK_PLAYER_PED_SET_WANTED_LEVEL_NO_DROP,
    HOOK_PLAYER_PED_CHEAT_WANTED_LEVEL,
    HOOK_PLAYER_PED_PED_CAN_BE_TARGETTED_VEHICLE_WISE,
    HOOK_PLAYER_PED_BUSTED,
    HOOK_PLAYER_PED_GET_PLAYER_INFO_FOR_THIS_PLAYER_PED,
    HOOK_ANNOY_PLAYER_PED,
    HOOK_PLAYER_PED_CLEAR_ADRENALINE,
    HOOK_GET_PAD_FROM_PLAYER,
    HOOK_CAN_PLAYER_START_MISSION,
    HOOK_CLEAR_WEAPON_TARGET,
    HOOK_CLEAR_3RD_PERSON_MOUSE_TARGET,
    HOOK_DO_STUFF_TO_GO_ON_FIRE,
    HOOK_MAKE_PLAYER_GROUP_DISAPPEAR,
    HOOK_MAKE_PLAYER_GROUP_REAPPEAR,
    HOOK_DOES_PLAYER_WANT_NEW_WEAPON,
    HOOK_PICK_WEAPON_ALLOWED_FOR_2_PLAYER,
    HOOK_FIND_TARGET_PRIORITY,
    HOOK_CAN_IK_REACH_THIS_TARGET,
    HOOK_RESET_SPRINT_ENERGY,
    HOOK_HANDLE_SPRINT_ENERGY,
    HOOK_RESET_PLAYER_BREATH,
    HOOK_REMOVE_PLAYER_PED,
    HOOK_DEACTIVATE_PLAYER_PED,
    HOOK_REACTIVATE_PLAYER_PED,
    HOOK_IS_HIDDEN,
    HOOK_GET_WEAPON_RADIUS_ON_SCREEN,
    HOOK_FORCE_GROUP_TO_ALWAYS_FOLLOW,
    HOOK_FORCE_GROUP_TO_NEVER_FOLLOW,
    HOOK_MAKE_CHANGES_FOR_NEW_WEAPON_BY_SLOT,
    HOOK_PLAYER_HAS_JUST_ATTACKED_SOMEONE,
];
