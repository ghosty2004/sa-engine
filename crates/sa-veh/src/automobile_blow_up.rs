//! `CAutomobile::BlowUpCar`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_core::rdata::{HALF, TEN, THIRTEEN_HUNDREDTHS};
use sa_core::views::MatrixLink;
use crate::views::AutomobileFlags;
use sa_core::view::View;
use crate::views::{Automobile, Bike};
use sa_core::views::PhysicalFlags;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, g, rd, wr, x, xi};

use crate::bindings::car_set_panel_damage as set_bumper_damage;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_world::bindings::stats_increment_stat;
use sa_pop::bindings::darkel_register_car_blown_up;
use sa_rwcore::bindings::frame_for_all_objects;
use sa_world::bindings::cam_shake;
use sa_world::bindings::entity_get_col_model;
use sa_world::bindings::set_door_damage;
use sa_world::bindings::start_fire_on as start_fire;
use sa_world::bindings::vehicle_change_law_enforcer_state as change_law_enforcer_state;
use crate::bindings::spawn_flying_component;
use sa_world::bindings::add_explosion;
orig! {
    pub(crate) fn clump_set_flags_7322f0(clump: GPtr<u8>, flags: u32) = cdecl 0x7322F0 => unported;
    pub(crate) fn damage_fuck_car_completely(d: GPtr<u8>, b: u32) = thiscall 0x6C25D0 => unported;
    pub(crate) fn kill_peds_in_vehicle(v: GPtr<u8>) = thiscall 0x6D1C80 => unported;
    fn kill_peds_getting_in_vehicle(v: GPtr<u8>) = thiscall 0x6D82F0 => unported;
}

use sa_world::world::water_creature::rand_unit;
use sa_core::timer::TIME_MS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_stream::views::ColModel;
use sa_stream::globals::USE_NEWS_HELI;
#[hook]
impl Automobile {
    /// Passengers count bits, health and +0x4DE cleared; a 0.4 camera shake; occupants and peds
    /// getting in killed; the siren/law flags cleared (decrementing the counters at
    /// 0x9690A8/0x9690AC); law enforcer state off; a fire (size 0.8, 7 s) started by the damager;
    /// the player's Darkel kill registered. The explosion (type 4, or 5 for the RC cars) goes at a
    /// random point of the col-model box (`[-k, k]` of max x along right, of max y along forward,
    /// `-(u + 0.5) * max z` vertically; k = 0.75 for automobiles and quads, else 0.1) with the
    /// given hide flag, no lifetime, sound, camera shake -1.
    #[hook(addr = 0x6B3780, conv = thiscall, name = "CAutomobile::BlowUpCar", this = "CAutomobile",
           expect = "83 EC 24 53 55 56 8B F1",
           route = "L2", hazards = "heap-writes",
           note = "rand at_site 0x6B37E4 (stat), 0x6B3A41/0x6B3AB3/0x6B3B0F (explosion point); spawns the bonnet, starts a fire and an explosion; the hide flag dword is passed on as the caller pushed it")]
    pub fn blow_up_car(self, damager: GPtr<u8>, hide: u32) {
        if !self.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
            return;
        }
        if damager == find_player_ped(-1) || damager == find_player_vehicle(-1, 0) {
            let pi = 0xB7_CD98 + 0x190 * usize::from(PLAYER_IN_FOCUS.get());
            let money = g::<i32>(pi + 0x140);
            money.write(money.read().wrapping_add(20));
            let f = g::<f32>(pi + 0x148);
            f.write(f32_of(x(f.read()).fadd_m(TEN.get())));
            let r = sa_core::orig::at_site(0x6B_37E4, sa_core::crt::rand);
            let v = r % 6000 + 4000;
            stats_increment_stat(0x7D, f32_of(xi(v)));
        }
        if (self.model_index().read() as i16) == 0x1E8 {
            USE_NEWS_HELI.set(0);
        }
        self.info().status().set(5);
        self.move_speed().z().write(f32_of(x(self.move_speed().z().read()).fadd_m(THIRTEEN_HUNDREDTHS.get())));
        self.physical_flags().update(|f| f | PhysicalFlags::RENDER_SCORCHED);
        self.time_when_blowed_up().write(TIME_MS.get());
        clump_set_flags_7322f0(self.rw_object().read(), 0x4000);
        damage_fuck_car_completely(self.ptr().byte_add(0x5A0), 0);
        let model = self.model_index().read() as i16;
        let rc = model == 0x234 || model == 0x1B9;
        if !rc {
            set_bumper_damage(self.into(), 5, 0);
            set_bumper_damage(self.into(), 6, 0);
            for door in 0..6 {
                set_door_damage(self.into(), door, 0);
            }
            spawn_flying_component(self.into(), 5, 1);
            let mut atomic = [0u32; 1];
            frame_for_all_objects(self.car_nodes().at(5).read().into(), 0x6A_0750, GPtr::<u8>::addr(GPtr::from_raw(&mut atomic as *mut [u32; 1]).cast()) as u32);
            if atomic[0] != 0 {
                wr::<u8>(GPtr::from_addr(atomic[0] as usize), 2, 0);
            }
        }
        self.bomb_on_board().set(0);
        self.health().write(0.0);
        self.bomb_timer().write(0);
        let pos = || {
            let m: MatrixLink = self.matrix().get();
            if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) }
        };
        let p = pos();
        cam_shake(GPtr::from_addr(0xB6_F028), f32::from_bits(0x3ECC_CCCD), f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)));
        kill_peds_in_vehicle(self.into());
        kill_peds_getting_in_vehicle(self.into());
        self.override_lights().set(0);
        self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON | VehicleFlags::LIGHTS_ON);
        self.vehicle_flags2().byte_remove(VehicleFlags2::SIREN_OR_ALARM);
        self.automobile_flags().update(|f| f.difference(AutomobileFlags::TAXI_LIGHT));
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_AMBULANCE_ON_DUTY) {
            self.vehicle_flags().byte_remove(VehicleFlags::IS_AMBULANCE_ON_DUTY);
            let c = g::<i32>(0x96_90A8);
            c.write(c.read().wrapping_sub(1));
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY) {
            self.vehicle_flags().byte_remove(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY);
            let c = g::<i32>(0x96_90AC);
            c.write(c.read().wrapping_sub(1));
        }
        change_law_enforcer_state(self.into(), 0);
        start_fire(GPtr::from_addr(0xB7_1F80), self.into(), damager, f32::from_bits(0x3F4C_CCCD), 1, 7000, 0);
        darkel_register_car_blown_up(self.into(), 0);
        let m: MatrixLink = self.matrix().get();
        let p = pos();
        let (mut px, mut py, mut pz) = (rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8));
        let sub = self.sub_kind().read().into_raw() as u32;
        let k = if sub == 0 || sub == 2 { 0.75f32 } else { f32::from_bits(0x3DCC_CCCD) };
        let lo = f32_of(x(k).fchs());
        let pick = |site: u32, o: isize| {
            let u = f32_of(rand_unit(site));
            let col = entity_get_col_model(self.into());
            x(k).fsub_m(lo).fmul_m(u).fadd_m(lo).fmul_m(rd::<f32>(col, o))
        };
        let v = pick(0x6B_3A41, 0xC);
        let dy = f32_of(v.fmul_m(m.right().y().read()));
        let dz = f32_of(v.fmul_m(m.right().z().read()));
        px = f32_of(v.fmul_m(m.right().x().read()).fadd_m(px));
        py = f32_of(x(py).fadd_m(dy));
        pz = f32_of(x(dz).fadd_m(pz));
        let m: MatrixLink = self.matrix().get();
        let v = pick(0x6B_3AB3, 0x10);
        let fy = f32_of(v.fmul_m(m.forward().y().read()));
        let fz = f32_of(v.fmul_m(m.forward().z().read()));
        px = f32_of(v.fmul_m(m.forward().x().read()).fadd_m(px));
        py = f32_of(x(fy).fadd_m(py));
        let u3 = f32_of(rand_unit(0x6B_3B0F));
        let col = entity_get_col_model(self.into());
        pz = f32_of(x(fz).fadd_m(pz).fsub(x(u3).fadd_m(HALF.get()).fmul_m(ColModel::from(col).bound_box().max().z().read())));
        let ty = if rc { 5 } else { 4 };
        add_explosion(self.into(), damager, ty, f32::from_bits(px.to_bits()), f32::from_bits(py.to_bits()), f32::from_bits(pz.to_bits()), 0, 1, f32::from_bits(0xBF80_0000), hide as u8);
    }
}

#[hook]
impl Bike {
    /// The bike version: only when it can be damaged (+0x42A bit 5); `ms.z += 0.13`, status 5, flag
    /// +0x40 bit 29, clump flags 0x4000, health and +0x4DE cleared, a 0.4 camera shake at the bike,
    /// occupants killed, +0x4A8 `&= 0xE7`, +0x428 `&= 0xAF`, law enforcer state off, an explosion
    /// (type 4, no lifetime, sound, shake -1, the hide flag) at the bike's position and the
    /// player's Darkel kill registered (no fire, no bonus, no rand).
    #[hook(addr = 0x6BEA10, conv = thiscall, name = "CBike::BlowUpCar", this = "CBike",
           expect = "56 8B F1 F6 86 2A 04 00 00 20",
           route = "L2", hazards = "heap-writes")]
    pub fn blow_up_car(self, damager: GPtr<u8>, hide: u32) {
        if !self.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
            return;
        }
        let z = f32_of(x(self.move_speed().z().read()).fadd_m(THIRTEEN_HUNDREDTHS.get()));
        self.move_speed().z().write(z);
        self.info().status().set(5);
        self.physical_flags().update(|f| f | PhysicalFlags::RENDER_SCORCHED);
        clump_set_flags_7322f0(self.rw_object().read(), 0x4000);
        self.health().write(0.0);
        self.bomb_timer().write(0);
        let pos = || {
            let m: MatrixLink = self.matrix().get();
            if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) }
        };
        let p = pos();
        cam_shake(GPtr::from_addr(0xB6_F028), f32::from_bits(0x3ECC_CCCD), f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)));
        kill_peds_in_vehicle(self.into());
        self.override_lights().set(0);
        self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON | VehicleFlags::LIGHTS_ON);
        change_law_enforcer_state(self.into(), 0);
        let p = pos();
        add_explosion(self.into(), damager, 4, f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)), 0, 1, f32::from_bits(0xBF80_0000), hide as u8);
        darkel_register_car_blown_up(self.into(), 0);
    }
}

#[hook]
impl Automobile {
    /// This module's registrations. Otherwise as BlowUpCar without the rewards: the news chopper
    /// clears 0xB7CB8C; without `detachWheels` `ms.z += 0.13`; wrecked status, flag +0x40 bit 29,
    /// blow-up time, clump flags 0x4000, `FuckCarCompletely(detachWheels)`; except for the RC
    /// Bandit (441) the bumpers and doors get `noSpawnFlyingComps`, the bonnet flies off unless
    /// that flag is set and its atomic is hidden unless `detachWheels`; passenger bits / health /
    /// +0x4DE cleared; a 0.4 camera shake unless `noCamShake`; occupants killed (not the peds
    /// getting in); the siren / law flags; law enforcer off. Without `detachWheels`: Darkel's
    /// blown-up car (player 0), a fire (0.8, 7 s, no creator) and an explosion of type 1 at the
    /// car's position (no lifetime, sound `explosionSound`, camera shake -1, visible).
    #[hook(addr = 0x6B3BB0, conv = thiscall, name = "CAutomobile::BlowUpCarCutSceneNoExtras", this = "CAutomobile",
           expect = "53 56 8B F1 F6 86 2A 04 00 00 20",
           route = "L2", hazards = "heap-writes",
           note = "spawns the bonnet, starts a fire and an explosion")]
    pub fn blow_up_car_cut_scene_no_extras(self, no_cam_shake: u32, no_flying: u32, detach: u32, sound: u32) {
        if !self.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
            return;
        }
        if (self.sub_kind().read().into_raw() as u32) == 4 && self.info().status().get() != 0 {
            let k = (i32::from(self.auto_pilot().car_mission().read() as i8) - 0x16) as u32;
            if k <= 0x29 && matches!(k, 0 | 13 | 14 | 15 | 37 | 40 | 41) {
                self.auto_pilot().car_mission().write(0x39);
                return;
            }
        }
        if (self.model_index().read() as i16) == 0x1E8 {
            USE_NEWS_HELI.set(0);
        }
        let detach = detach as u8 != 0;
        if !detach {
            self.move_speed().z().write(f32_of(x(self.move_speed().z().read()).fadd_m(THIRTEEN_HUNDREDTHS.get())));
        }
        self.info().status().set(5);
        self.physical_flags().update(|f| f | PhysicalFlags::RENDER_SCORCHED);
        self.time_when_blowed_up().write(TIME_MS.get());
        clump_set_flags_7322f0(self.rw_object().read(), 0x4000);
        damage_fuck_car_completely(self.ptr().byte_add(0x5A0), u32::from(detach));
        if (self.model_index().read() as i16) != 0x1B9 {
            set_bumper_damage(self.into(), 5, no_flying);
            set_bumper_damage(self.into(), 6, no_flying);
            for door in 0..6 {
                set_door_damage(self.into(), door, no_flying);
            }
            if no_flying as u8 == 0 {
                spawn_flying_component(self.into(), 5, 1);
            }
            if !detach {
                let mut atomic = [0u32; 1];
                frame_for_all_objects(self.car_nodes().at(5).read().into(), 0x6A_0750, GPtr::<u8>::addr(GPtr::from_raw(&mut atomic as *mut [u32; 1]).cast()) as u32);
                if atomic[0] != 0 {
                    wr::<u8>(GPtr::from_addr(atomic[0] as usize), 2, 0);
                }
            }
        }
        self.health().write(0.0);
        self.bomb_timer().write(0);
        self.bomb_on_board().set(0);
        let pos = || {
            let m: MatrixLink = self.matrix().get();
            if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) }
        };
        if no_cam_shake as u8 == 0 {
            let p = pos();
            cam_shake(GPtr::from_addr(0xB6_F028), f32::from_bits(0x3ECC_CCCD), rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8));
        }
        kill_peds_in_vehicle(self.into());
        self.override_lights().set(0);
        self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON | VehicleFlags::LIGHTS_ON);
        self.vehicle_flags2().byte_remove(VehicleFlags2::SIREN_OR_ALARM);
        self.automobile_flags().update(|f| f.difference(AutomobileFlags::TAXI_LIGHT));
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_AMBULANCE_ON_DUTY) {
            self.vehicle_flags().byte_remove(VehicleFlags::IS_AMBULANCE_ON_DUTY);
            let c = g::<i32>(0x96_90A8);
            c.write(c.read().wrapping_sub(1));
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY) {
            self.vehicle_flags().byte_remove(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY);
            let c = g::<i32>(0x96_90AC);
            c.write(c.read().wrapping_sub(1));
        }
        change_law_enforcer_state(self.into(), 0);
        if detach {
            return;
        }
        darkel_register_car_blown_up(self.into(), 0);
        start_fire(GPtr::from_addr(0xB7_1F80), self.into(), GPtr::NULL, f32::from_bits(0x3F4C_CCCD), 1, 7000, 0);
        let p = pos();
        add_explosion(self.into(), GPtr::NULL, 1, rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8), 0, sound as u8, f32::from_bits(0xBF80_0000), 0);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_BLOW_UP_CAR,
    HOOK_BIKE_BLOW_UP_CAR,
    HOOK_AUTOMOBILE_BLOW_UP_CAR_CUT_SCENE_NO_EXTRAS,
];
