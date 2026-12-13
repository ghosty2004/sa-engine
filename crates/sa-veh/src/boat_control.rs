//! `CBoat::ProcessControl` (0x6F1770), the `boat` scenario's
//! blocker. Ported from the 1.0 US bytes; gta-reversed's reading was an aid only (where it differs the bytes win: the
//! anchor heading marker is -9999.99, the burning timer adds the frame's whole milliseconds, the fire offset's z is
//! raised by 1.0, statuses 2 / 3 run the AI). Unverified (docs/verify/HOWTO.md).

use crate::rdata::{ZERO_POINT_000008000001, ZERO_POINT_0064000003};
use sa_core::rdata::{FIVE, HALF, ONE, ONE_SIXTH, THOUSAND, ONE_TWELFTH, QUARTER, TWENTY_FIVE, ZERO, ONE_FIFTIETH, NINETEEN_TWENTIETHS};
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::Boat;
use sa_core::views::{Entity, PhysicalFlags};
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::field::{ptr_of as buf, v3_ptr as vp};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_core::crt::rand_at;
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt};
use sa_math::x87::X87;

use crate::automobile_control::process_boat_control;
use crate::bindings::{
    audio_service, do_drive_by_shootings, event_vehicle_on_fire_ctor, event_vehicle_on_fire_dtor, process_car_alarm,
    process_delayed_explosion, update_clump_alpha,
};
use crate::common::{f32_of, ftol32, g, rd, wr, x};
use crate::mvpb_a1::flying_control;
use sa_core::bindings::{find_player_ped, find_player_vehicle, fx_play, matrix_rotate_z};
use sa_pop::bindings::{steer_ai_car_with_physics, update_car_ai};
use sa_pop::carctrl3::{time_ms, time_step as ts};
use sa_world::bindings::{
    event_group_add, find_player_centre_of_world_no_sniper_shift, fx_create_system, fx_kill, get_event_global_group,
    get_modelling_matrix, get_percentage_progress, get_vehicle_appearance, physical_process_control, ped_say,
};
use sa_world::world::common::entity_pos;
/// , inlined in the original.
use sa_world::world::entity::get_heading as heading;
use sa_world::world::stats_travel::speed_sq;
use sa_world::views::VehicleFlags;
use crate::globals::PLANE_MIN_PROP_SPEED;
use crate::globals::PLANE_STD_PROP_SPEED;
use crate::globals::PLANE_MAX_PROP_SPEED;
use crate::globals::PLANE_ROC_PROP_SPEED;

orig! {
    fn prune_wake_trail(b: GPtr<u8>) = thiscall 0x6F0E20 => crate::wake_locks_component_rotation::boat_prune_wake_trail;
    fn do_fixed_machine_guns(v: GPtr<u8>) = thiscall 0x73F400 => crate::vehicle_flight_targets::do_fixed_machine_guns;
    fn v_process_control_inputs(v: GPtr<u8>, pad: u32) = thiscall vslot 0x60 => unported;
    fn v_blow_up_car(v: GPtr<u8>, damager: GPtr<u8>, hide: u32) = thiscall vslot 0xA4 => unported;
}

/// The anchor heading's "none" value (-9999.99f).
const NO_HEADING: u32 = 0xC61C_3FF6;

#[hook]
impl Boat {
    /// The audio service, the wake trail, the delayed explosion; a scorched hull sinks (buoyancy -=
    /// mass * 8e-6 while above mass * 0.0064); a Predator chasing a wanted player's boat picks its
    /// next talk time. By status: 0 the driver's inputs, the Predator's guns and the drive-by; 2
    /// the AI and the plain physics, then (in water) done; 3 the AI and its steering; 4 / 5 parked
    /// (in water, no steering, brake 0.5) and frozen beyond 150 m of the player. The engine speed
    /// follows the throttle (statuses 0 / 3 / 8; the plane's propeller constants, x5 rate with
    /// throttle; the Skimmer idles at the standard speed), else decays by 0.95. A collision above
    /// 25 damage costs health (the player's boat less; a driver shouts above 60); below 460 health
    /// a fire burns within 200 m of the camera (below 250: the `fire_car` system, the on-fire
    /// event, and the blow-up after five seconds). Then the physics, `ProcessBoatControl`, the
    /// Skimmer's (or the flying-boats cheat's) flight and the anchor.
    #[hook(addr = 0x6F1770, conv = thiscall, name = "CBoat::ProcessControl", this = "CBoat", expect = "64 A1 00 00 00 00 6A FF 68 38 89 84 00",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "FSQRT of the player distance, FPATAN of the anchor heading; rand at_site 0x6F1849; the on-fire event lives on the Rust stack; the SEH frame is not reproduced; ProcessBoatControl's bool dwords carry stack garbage above their low byte in the original")]
    pub fn process_control(self) {
        audio_service(self.ptr().byte_add(0x138));
        prune_wake_trail(self.into());
        process_delayed_explosion(self.into());
        if self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED)
            && lt(x(self.mass().read()).fmul_m(ZERO_POINT_0064000003.get()), x(self.buoyancy_constant().read()))
        {
            let b = x(self.mass().read()).fmul_m(ZERO_POINT_000008000001.get()).fsubr_m(self.buoyancy_constant().read());
            self.buoyancy_constant().write(f32_of(b));
        }
        let pd = rd::<GPtr<u8>>(find_player_ped(-1), 0x480);
        let wanted = if pd.is_null() { GPtr::<u8>::from_addr(0) } else { rd::<GPtr<u8>>(pd, 0) };
        if rd::<i32>(wanted, 0x2C) > 0 && self.model_index().read() == 0x1AE {
            let pv = find_player_vehicle(-1, 0);
            if !pv.is_null() && get_vehicle_appearance(pv) == 4 {
                let mission = self.auto_pilot().car_mission().read() as i8;
                if mission >= 2 && (mission <= 5 || mission == 0x15) {
                    let now = time_ms();
                    if now > self.next_talk_timer().read() {
                        let r = (rand_at(0x6F_1849) as u32) & 0xFFF;
                        self.next_talk_timer().write(r.wrapping_add(now).wrapping_add(0x1194));
                    }
                }
            }
        }
        update_clump_alpha(self.into());
        process_car_alarm(self.into());
        let unlock = || {
            wr::<u8>(self.ptr(), 0x5AC, rd::<u8>(self.ptr(), 0x5AC) & 0xFB);
            self.locked_heading().write(f32::from_bits(NO_HEADING));
        };
        let in_water = || {
            wr::<u8>(self.ptr(), 0x5AC, rd::<u8>(self.ptr(), 0x5AC) | 3);
            self.physical_flags().update(|f| f | PhysicalFlags::SUBMERGED_IN_WATER);
        };
        match self.info().status().get() {
            0 => {
                unlock();
                let driver: Ped = self.driver().get();
                if !driver.is_null() {
                    v_process_control_inputs(self.into(), driver.ped_type().read() as u32);
                }
                if self.model_index().read() == 0x1AE {
                    do_fixed_machine_guns(self.into());
                }
                do_drive_by_shootings(self.into());
            }
            2 => {
                unlock();
                update_car_ai(self.into());
                physical_process_control(self.into());
                in_water();
                return;
            }
            3 => {
                unlock();
                update_car_ai(self.into());
                steer_ai_car_with_physics(self.into());
            }
            4 | 5 => {
                in_water();
                self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
                self.steer_angle().write(0.0);
                self.brake_pedal().write(0.5);
                self.gas_pedal().write(0.0);
                let p = entity_pos(self.into());
                let c = find_player_centre_of_world_no_sniper_shift(0);
                let dz = x(rd::<f32>(p, 8)).fsub_m(rd::<f32>(c, 8));
                let dy = x(rd::<f32>(p, 4)).fsub_m(rd::<f32>(c, 4));
                let dx = x(rd::<f32>(p, 0)).fsub_m(rd::<f32>(c, 0));
                let d = dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz)).fsqrt();
                if !le_or_nan(d, x(150.0)) {
                    for o in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
                        wr::<u32>(self.ptr(), o, 0);
                    }
                    return;
                }
            }
            _ => {}
        }
        let status = self.info().status().get();
        // the engine (propeller) speed
        if status == 0 || status == 8 || status == 3 {
            let mut roc = PLANE_ROC_PROP_SPEED.get();
            let mut target = x(ZERO.get());
            let gas = || x(self.gas_pedal().read());
            if self.model_index().read() == 0x1CC {
                target = x(PLANE_STD_PROP_SPEED.get());
            } else if gas().fcom(x(ZERO.get())).test_parity(0x44) {
                roc = f32_of(x(PLANE_ROC_PROP_SPEED.get()).fmul_m(FIVE.get()));
            }
            if gt(gas(), x(ZERO.get())) {
                target = x(PLANE_MAX_PROP_SPEED.get()).fsub_m(PLANE_STD_PROP_SPEED.get()).fmul_m(self.gas_pedal().read()).fadd_m(PLANE_STD_PROP_SPEED.get());
            } else if !ge_or_nan(gas(), x(ZERO.get())) {
                target = x(PLANE_STD_PROP_SPEED.get()).fsub_m(PLANE_MIN_PROP_SPEED.get()).fmul_m(self.gas_pedal().read()).fadd_m(PLANE_STD_PROP_SPEED.get());
            }
            let e = target.fsub_m(self.engine_speed().read()).fmul_m(ts()).fmul_m(roc).fadd_m(self.engine_speed().read());
            self.engine_speed().write(f32_of(e));
        } else if gt(x(self.engine_speed().read()), x(ZERO.get())) {
            self.engine_speed().write(f32_of(x(self.engine_speed().read()).fmul_m(NINETEEN_TWENTIETHS.get())));
        }
        // collision damage
        let mut dmg = f32_of(x(self.damage_intensity().read()).fmul_m(rd::<f32>(Vehicle::from(self).handling_data().read(), 0xC8)));
        if gt(x(dmg), x(25.0)) && status != 5 && !x(self.health().read()).fcom(x(250.0)).c0() {
            let saved = self.health().read();
            if status == 0 && !get_percentage_progress().fcom(x(100.0)).c0() {
                dmg = f32_of(x(dmg).fmul_m(HALF.get()));
            }
            let less = rd::<i8>(self.ptr(), 0x429) < 0;
            let loss = if self == find_player_vehicle(-1, 0) {
                let d = x(dmg).fsub_m(TWENTY_FIVE.get());
                if less { d.fmul_m(ONE_SIXTH.get()) } else { d.fmul_m(HALF.get()) }
            } else {
                let driver: Ped = self.driver().get();
                if gt(x(dmg), x(60.0)) && !driver.is_null() {
                    ped_say(driver.into(), 0x44, 0, 1.0, 0, 0, 0);
                }
                let d = x(dmg).fsub_m(TWENTY_FIVE.get());
                if less { d.fmul_m(ONE_TWELFTH.get()) } else { d.fmul_m(QUARTER.get()) }
            };
            self.health().write(f32_of(loss.fsubr_m(self.health().read())));
            let h = x(self.health().read()).fcom(x(ZERO.get()));
            if !h.test_parity(0x41) && gt(x(saved), x(ZERO.get())) {
                self.health().write(1.0);
                self.entity_that_set_us_on_fire().bits().write(self.damage_entity().bits().read());
            }
        }
        // fire
        let health = x(self.health().read());
        if health.fcom(x(460.0)).test_parity(0x41) || self.info().status().get() == 5 {
            self.blow_up_timer().write(0.0);
            let f = self.fire_particle().read();
            if !f.is_null() {
                fx_kill(f);
                self.fire_particle().write(GPtr::NULL);
            }
        } else {
            let p = entity_pos(self.into());
            let cam = entity_pos(GPtr::from_addr(0xB6_F028));
            let near = |i: isize| lt(x(rd::<f32>(p, i)).fsub_m(rd::<f32>(cam, i)).fabs(), x(200.0));
            if near(0) && near(4) {
                let mut off = match self.model_index().read() as i16 {
                    0x1C4 => [f32::from_bits(0x3ECC_CCCD), f32::from_bits(0xC019_999A), f32::from_bits(0x3F4C_CCCD)],
                    0x1C5 => [2.0, -1.0, 0.5],
                    _ => [-1.5, -0.5, f32::from_bits(0x3F99_999A)],
                };
                off[2] = f32_of(x(off[2]).fadd_m(ONE.get()));
                if lt(x(self.health().read()), x(250.0)) {
                    if self.fire_particle().bits().read() == 0 {
                        let mm = get_modelling_matrix(self.into());
                        if !mm.is_null() {
                            let fx = fx_create_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(0x85_AA68), vp(&mut off), mm, 0);
                            self.fire_particle().write(fx);
                            if !fx.is_null() {
                                fx_play(fx);
                                let mut ev_b = [0u32; 16];
                                let ev = buf(&mut ev_b);
                                event_vehicle_on_fire_ctor(ev, self.into());
                                event_group_add(get_event_global_group(), ev, 0);
                                event_vehicle_on_fire_dtor(ev);
                            }
                        }
                    }
                    let n = ftol32(x(ts()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
                    let t = X87::from_f64_exact(f64::from(n as u32)).fadd_m(self.blow_up_timer().read());
                    self.blow_up_timer().write(f32_of(t));
                    if gt(t, x(5000.0)) {
                        v_blow_up_car(self.into(), GPtr::<u8>::from(self.entity_that_set_us_on_fire().read()), 0);
                    }
                }
            }
        }
        let hit_wall = (Entity::from(self).flags().read().bits() >> 12) & 1;
        let post = u32::from(gt(x(self.damage_intensity().read()), x(ZERO.get())) && gt(x(self.last_collision_impact_velocity().z().read()), x(f32::from_bits(0x3DCC_CCCD))));
        physical_process_control(self.into());
        process_boat_control(self.into(), GPtr::<u8>::from(self.boat_handling().read()), self.ptr().byte_add(0x640), hit_wall, post);
        let marker = f32::from_bits(NO_HEADING);
        if self.model_index().read() == 0x1CC {
            if gt(x(self.engine_speed().read()), x(PLANE_MIN_PROP_SPEED.get())) || gt(speed_sq(self.into()), X87::from_f64_exact(0.05)) {
                flying_control(self.into(), 3, marker, marker, marker, marker);
            }
        } else if g::<u8>(0x96_9153).read() != 0 {
            flying_control(self.into(), 5, marker, marker, marker, marker);
        }
        if rd::<u8>(self.ptr(), 0x5AC) & 4 == 0 {
            return;
        }
        self.move_speed().x().write(0.0);
        self.move_speed().y().write(0.0);
        if self.locked_heading().read().to_bits() == NO_HEADING {
            self.locked_heading().write(f32_of(heading(self.into())));
            return;
        }
        let angle = f32_of(x(self.locked_heading().read()).fsub(heading(self.into())));
        let m: MatrixLink = self.matrix().get();
        let p = entity_pos(self.into());
        let pos = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
        matrix_rotate_z(m.into(), angle);
        for (i, v) in pos.into_iter().enumerate() {
            wr::<u32>(self.matrix().get().into(), 0x30 + i as isize * 4, v);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_BOAT_PROCESS_CONTROL];
