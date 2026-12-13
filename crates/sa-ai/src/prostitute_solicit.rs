//! `CTaskComplexProstituteSolicit` (PEDHIT: reached by the wander scan of a ped near the player's car, then her
//! task's sub-tasks): `IsTaskValid`, `CreateSubTask` and (FRONTIER-1) `ControlSubTask`. Ported from the 1.0 US bytes (`IsTaskValid` 0x661BB0 with
//! the displaced fragment 0x40160B, which only loads `ped+0x46C`; `CreateSubTask` 0x666360 leaves through the
//! fragment 0x401BAF, which only reloads the SEH link).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use sa_core::orig::at_site;

use crate::common::*;
use sa_world::world::common::entity_pos as pos;

use sa_world::bindings::car_enter_exit_get_position_to_open_car_door as position_to_open_car_door;
use crate::bindings::intel_get_ped_entities;
use crate::bindings::pad_conversation_no_just_down;
use crate::bindings::pad_conversation_yes_just_down;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_invert as matrix_invert_into;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::messages_clear_messages;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_world::bindings::apply_turn_force_6 as physical_apply_turn_force;
use sa_world::bindings::audio_add_event as vehicle_audio_add_audio_event;
use sa_world::bindings::car_drive_ctor;
use sa_world::bindings::enter_car_as_passenger_ctor;
use sa_world::bindings::get_player_info as player_ped_get_player_info;
use sa_world::bindings::get_vehicle_appearance as vehicle_get_appearance;
use sa_world::bindings::is_coop_game_going_on;
use sa_world::bindings::is_player_on_a_mission;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
use sa_world::bindings::pad_get_accelerate;
use sa_world::bindings::pad_get_brake;
use sa_world::bindings::pad_start_shake;
use sa_world::bindings::player_info_add_health;
use sa_world::bindings::speech_set_cj_mood;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::turn_to_face_entity_ctor as turn_ctor_entity;
use sa_world::bindings::vector_mul_scalar;
use sa_world::bindings::vehicle_is_on_its_side;
use sa_world::bindings::vehicle_is_upside_down;
use crate::bindings::is_task_valid;
use sa_world::bindings::wanted_set_wanted_level;
use sa_world::bindings::seek_entity_xy_offset_ctor as seek_entity_xy_ctor;
use sa_core::rdata::ONE_FIFTEENTH;
use sa_core::shared_globals::THE_TEXT;
use sa_core::rdata::NINE_SIXTEENTHS;
use sa_core::rdata::FOUR_HUNDRED_AT_86F850;
use sa_core::rdata::FIFTY_SIX_POINT_25;
use sa_core::rdata::SIXTEEN_AT_86F85C;
use sa_core::rdata::ONE_AT_86FC2C;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
use sa_input::pad::PADS_ARRAY;
orig! {
}

/// `CTaskComplexProstituteSolicit::IsTaskValid(CPed* prostitute, CPed* client)` (0x661BB0, cdecl; AL): true only
/// when `client` is the player (`FindPlayerPed(-1)`, non-null) in a vehicle (+0x46C bit 8, +0x58C), without
/// player-data flag +0x474 bit 6, whose player data's +0xA4 is unset or `prostitute`; the vehicle is a car
/// (`GetVehicleAppearance() == 1`), neither upside down nor on its side; the client's simplest active task is
/// 0x2C5 (the active task is not null-checked); the client drives it (+0x460); the prostitute is not in a vehicle
/// and its +0x484 byte is 0, or she is in this one and it is 1; the vehicle's +0x488 byte is non-zero and its
/// handling flags +0xCC bit 9 are clear; `|client - prostitute|² <= 100.0f` (0x86F840; NaN passes); no mission
/// and no co-op game.
#[hook(addr = 0x661BB0, conv = cdecl, name = "CTaskComplexProstituteSolicit::IsTaskValid",
       expect = "83 EC 0C 56 57 6A FF",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn prostitute_solicit_is_task_valid(prostitute: GPtr<u8>, client: GPtr<u8>) -> u8 {
    if find_player_ped(-1) != client || client.is_null() {
        return 0;
    }
    if rd::<u32>(client, 0x46C) & 0x100 == 0 {
        return 0;
    }
    let veh = rd::<GPtr<u8>>(client, 0x58C);
    if veh.is_null() || rd::<u8>(client, 0x474) & 0x40 != 0 {
        return 0;
    }
    let target = rd::<GPtr<u8>>(rd::<GPtr<u8>>(client, 0x480), 0xA4);
    if !target.is_null() && target != prostitute {
        return 0;
    }
    if vehicle_get_appearance(veh) as i32 != 1
        || vehicle_is_upside_down(rd::<GPtr<u8>>(client, 0x58C)) != 0
        || vehicle_is_on_its_side(rd::<GPtr<u8>>(client, 0x58C)) != 0
    {
        return 0;
    }
    let t = tm_get_simplest_active_task(rd::<GPtr<u8>>(client, 0x47C).byte_add(4));
    if task_get_type(t) != 0x2C5 {
        return 0;
    }
    let veh = rd::<GPtr<u8>>(client, 0x58C);
    if rd::<GPtr<u8>>(veh, 0x460) != client {
        return 0;
    }
    let pv = rd::<GPtr<u8>>(prostitute, 0x58C);
    if pv.is_null() {
        if rd::<u8>(veh, 0x484) != 0 {
            return 0;
        }
    } else if pv != veh || rd::<u8>(pv, 0x484) != 1 {
        return 0;
    }
    if rd::<u8>(veh, 0x488) == 0 || (rd::<u32>(rd::<GPtr<u8>>(veh, 0x384), 0xCC) >> 9) & 1 != 0 {
        return 0;
    }
    let mut d = [0f32; 3];
    vector_sub(GPtr::from_raw(d.as_mut_ptr()).cast(), pos(client), pos(prostitute));
    let sq = X87::from_f64_exact(vector_magnitude_sqr(GPtr::from_raw(d.as_mut_ptr()).cast()).to_f64());
    if !sq.fcom(x(100.0)).test_any(0x41) {
        return 0;
    }
    if is_player_on_a_mission() != 0 || is_coop_game_going_on() != 0 {
        return 0;
    }
    1
}

/// `(x² + y²) + z²` of `pos - p` with `pos` read from memory and the x difference stored as f32 first
/// (`CreateSubTask`'s inline door distances).
fn dist_sq(pos: GPtr<u8>, p: &[f32; 3], store_x: bool) -> X87 {
    let dz = x(rd::<f32>(pos, 8)).fsub_m(p[2]);
    let dy = x(rd::<f32>(pos, 4)).fsub_m(p[1]);
    let dx = x(rd::<f32>(pos, 0)).fsub_m(p[0]);
    let xx = if store_x {
        let s = dx.to_f32();
        x(s).fmul_m(s)
    } else {
        dx.fmul(dx)
    };
    xx.fadd(dy.fmul(dy)).fadd(dz.fmul(dz))
}

#[hook]
impl TaskComplexProstituteSolicit {
    /// `CTaskComplexProstituteSolicit::CreateSubTask(int32 taskType, CPed* ped)` (0x666360, thiscall, `ret 8`; the
    /// client at +0xC, its vehicle at client +0x58C):
    /// - 0x2C0: `CTaskComplexLeaveCar(vehicle, 0, 0, true, false)` (0x34 bytes);
    /// - 0x2BC: `CTaskComplexEnterCarAsPassenger(vehicle, 8, false)` (0x50);
    /// - 0xCB: `CTaskSimpleStandStill(5000, false, false, 8.0f)` (0x20);
    /// - 0x2D5: flags word +0x2C = (w & ~2) | 1, then `CTaskComplexCarDrive(vehicle)` (0x24);
    /// - 0x398: `CTaskComplexTurnToFaceEntityOrCoord(client, [0x86FC7C], [0x86FC80])` (0x28);
    /// - 0x38B: the passenger (door 10) or driver (door 8) door position (`GetPositionToOpenCarDoor`), whichever is
    ///   nearer the ped (door 8 unless door 8 is strictly farther: `(dx² + dy²) + dz²`, door 10's x difference stored
    ///   as f32), turned into the vehicle's frame by the inverse matrix; then
    ///   `CTaskComplexSeekEntity<XYOffset>(vehicle, 50000, 1000, [0x86FC2C], [0x86FC28], [0x86FC30], false, false)` (0x58)
    ///   with that offset at +0x44 (written even when the allocation failed, as the original).
    /// Any other type, or a failed allocation (except the last case): null.
    #[hook(addr = 0x666360, conv = thiscall, name = "CTaskComplexProstituteSolicit::CreateSubTask",
           expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "the CMatrix local's unwritten bytes are 0 here; the SEH frame is not reproduced")]
    pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> {
        let veh = || self.client().get().vehicle().get();
        let alloc = task_new;
        match ty {
            0x2C0 => {
                let t = alloc(0x34);
                if t.is_null() { t } else { leave_car_ctor(t, veh().into(), 0, 0, 1, 0) }
            }
            0x2BC => {
                let t = alloc(0x50);
                if t.is_null() { t } else { enter_car_as_passenger_ctor(t, veh().into(), 8, 0) }
            }
            0xCB => {
                let t = alloc(0x20);
                if t.is_null() { t } else { stand_still_ctor(t, 5000, 0, 0, f32::from_bits(8.0f32.to_bits())) }
            }
            0x2D5 => {
                self.flags_2c().write(TaskComplexProstituteSolicitFlags::from_bits_retain((self.flags_2c().read().bits() & 0xFFFD) | 1));
                let t = alloc(0x24);
                if t.is_null() { t } else { car_drive_ctor(t, veh().into()) }
            }
            0x398 => {
                let t = alloc(0x28);
                if t.is_null() {
                    t
                } else {
                    turn_ctor_entity(t, self.client().read().into(), HEADING_A.get(), HEADING_B.get())
                }
            }
            0x38B => {
                let mut m = [0u32; 18];
                let mp: GPtr<u8> = GPtr::from_raw(m.as_mut_ptr()).cast();
                matrix_invert_into(rd::<GPtr<u8>>(veh().into(), 0x14), mp);
                let (mut p10, mut p8) = ([0f32; 3], [0f32; 3]);
                position_to_open_car_door(GPtr::from_raw(p10.as_mut_ptr()).cast(), veh().into(), 10);
                position_to_open_car_door(GPtr::from_raw(p8.as_mut_ptr()).cast(), veh().into(), 8);
                let s10 = dist_sq(pos(ped.into()), &p10, true);
                let s8 = dist_sq(pos(ped.into()), &p8, false);
                let mut door = if !s8.fcom(s10).test_any(0x41) { p10 } else { p8 };
                let mut off = [0f32; 3];
                matrix_mul_vec(GPtr::from_raw(off.as_mut_ptr()).cast(), mp, GPtr::from_raw(door.as_mut_ptr()).cast());
                let mut t = alloc(0x58);
                if !t.is_null() {
                    t = seek_entity_xy_ctor(
                        t,
                        veh().into(),
                        50000,
                        1000,
                        ONE_AT_86FC2C.ptr().cast::<u32>().read(),
                        g::<u32>(0x86_FC28).read(),
                        g::<u32>(0x86_FC30).read(),
                        0,
                        0,
                    );
                }
                for (i, v) in off.iter().enumerate() {
                    wr::<f32>(t, 0x44 + 4 * i as isize, *v);
                }
                matrix_dtor(mp);
                t
            }
            _ => GPtr::NULL,
        }
    }
}

/// `TheText.Get(key)` added to the message queue (`AddMessageQ(text, time, 1, true)`).
fn message(key: usize, time: u32) {
    messages_add_message_q(text_get(THE_TEXT.ptr().cast::<u8>(), g::<u8>(key)), time, 1, 1);
}

use sa_pop::carctrl4::lt_k as below;
use crate::views::{TaskComplexProstituteSolicit, TaskComplexProstituteSolicitFlags};
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata;
#[hook]
impl TaskComplexProstituteSolicit {
    /// `CTaskComplexProstituteSolicit::ControlSubTask(CPed* prostitute)` (0x6669D0, thiscall, `ret 4`). Fields: +0x8 the
    /// sub-task, +0xC the client, +0x10 the meeting point, +0x1C / +0x20 / +0x24 times, +0x28 / +0x2A word counters,
    /// +0x2C flag word. Unreversed in gta-reversed; from the 1.0 US bytes:
    /// - flag bit 8 is set to bit 1; an invalid solicit (`IsTaskValid(prostitute, client)` false) sets bit 2, clears 8;
    /// - `dt = ftol(CTimer::ms_fTimeStep * [0x858B38] * [0x858C4C])`;
    /// - bit 2 set (leaving): with +0x2A running, count it down by dt and when it ends set the CJ mood (9, 120000) and let
    ///   the client say 0xB (+0x2A = 0); with +0x2A at 0 start the leave-car sub-task 0x2C0 once the current one aborts;
    /// - sub-task 0xCB (waiting at the window): conversation "yes" (bit 10, the client says 0xC4, next sub-task) or "no"
    ///   (the client says 0xC3, bit 2);
    /// - 0x38B / 0x2BC (walking to / entering the car): bit 2 when the car is farther than `[0x86F85C]` (squared) from
    ///   the meeting point;
    /// - 0x2D5 (in the car): unless `[0xB6F0D8] == 1` (then +0x1C = now, +0x2A = 8000, bits 7 and 11, bit 8 cleared):
    ///   "stopped" = `|car speed * 50|² < [0x86F84C]` (bit 7 and +0x1C restarted otherwise); once a second the scanner's 16
    ///   peds set bits 4 / 3 (`|ped - prostitute|²` below `[0x86F854]` / `[0x86F850]`), and a cop (type 6) with bit 1 and
    ///   no wanted level who sees the client (line of sight with the car's collision bit cleared) sets bit 5; then
    ///   bit 0 (parked): after 4 s stopped, the help text 0x86FC60 (bit 0 → 1) or, when bit 3, 0x86FC58 once (bit 12);
    ///   bit 1 (in action): bit 6 counts a stat 0xBE once; accelerate / brake, bit 4 or a cop who saw (wanted level 1)
    ///   stop it (bits 0 and 11, +0x1C = now; messages 0x86FC3C / 0x86FC58 by the random draw and +0x2A); otherwise the
    ///   rocking (+0x28 counts down, a random range `[-0.5, -0.9]` force by +0x2A, pad shake below 1000, a turn force on
    ///   the car on one side by the random's bit 0, vehicle audio event 0x6C, ped speech 0x70 / 0x74 with bit 9), then
    ///   +0x2A counts down (bit 2 at 0) and every second the client pays 2 (money cheat: earns 2; stat 0x21, the
    ///   prostitute's +0x756 counter) or, broke, the scene ends (messages 0x86FC44 / 0x86FC3C), and gets 2 health unless
    ///   bit 11.
    ///
    /// Returns the current sub-task unless noted.
    #[hook(addr = 0x6669D0, conv = thiscall, name = "CTaskComplexProstituteSolicit::ControlSubTask",
           this = "CTaskComplexProstituteSolicit", expect = "83 EC 30 53 56 8B F1",
           route = "L2", hazards = "heap-writes",
           note = "rand at_site 0x666EA5 (and inside GetRandomNumberInRange); messages, stats, money, pad shake, turn force on the client's car")]
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get();
        let client = || self.client().get();
        let fl = || self.flags_2c().read().bits();
        let set_fl = |v: u16| self.flags_2c().write(TaskComplexProstituteSolicitFlags::from_bits_retain(v));
        let f = fl();
        if f & 2 != 0 {
            if f & 0x100 == 0 {
                set_fl(f | 0x100);
            }
        } else if f & 0x100 != 0 {
            set_fl(f & 0xFEFF);
        }
        if is_task_valid(ped.into(), client().into()) == 0 {
            set_fl((fl() & 0xFEFF) | 4);
        }
        let dt = ftol32(
            x(g::<f32>(0xB7_CB5C).read())
                .fmul_m(rdata::ONE_FIFTIETH.get())
                .fmul_m(rdata::THOUSAND.get()),
        );
        let pad = PADS_ARRAY.ptr().cast::<u8>();

        if self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::TASK_CAN_BE_FINISHED) {
            let c = self.current_timer().read() as u16;
            if c != 0 {
                let n = u32::from(c).wrapping_sub(dt as u32) as u16;
                self.current_timer().write(n as i16);
                if n as i16 > 0 {
                    return sub().into();
                }
                speech_set_cj_mood(9, 120_000, -1i32 as u32, -1i32 as u32, -1i32 as u32);
                ped_say(client().into(), 0xB, 0, 1.0, 0, 0, 0);
                let r = sub();
                self.current_timer().write(0);
                return r.into();
            }
            if task_get_type(sub().into()) == 0x2C0 {
                return sub().into();
            }
            if task_make_abortable(sub().into(), ped.into(), 1, GPtr::NULL) == 0 {
                return sub().into();
            }
            return self.create_sub_task(0x2C0, ped);
        }

        if task_get_type(sub().into()) == 0xCB {
            if pad_conversation_yes_just_down(pad) != 0 {
                self.flags_2c().byte_insert(TaskComplexProstituteSolicitFlags::PLAYER_HAS_ACCEPTED_SEX_PROPOSITION);
                let c = client();
                if !c.is_null() {
                    ped_say(c.into(), 0xC4, 0, 1.0, 0, 0, 0);
                }
                return task_create_next_sub_task(self.into(), ped.into());
            }
            if pad_conversation_no_just_down(pad) == 0 {
                return sub().into();
            }
            let c = client();
            if !c.is_null() {
                ped_say(c.into(), 0xC3, 0, 1.0, 0, 0, 0);
            }
            set_fl(fl() | 4);
            return sub().into();
        }
        if task_get_type(sub().into()) == 0x38B || task_get_type(sub().into()) == 0x2BC {
            let p = pos(rd::<GPtr<u8>>(client().into(), 0x58C));
            let dx = x(rd::<f32>(p, 0)).fsub_m(self.vehicle_posn().x().read());
            let dy = x(rd::<f32>(p, 4)).fsub_m(self.vehicle_posn().y().read());
            let dz = x(rd::<f32>(p, 8)).fsub_m(self.vehicle_posn().z().read());
            let sq = dx.fmul(dx).fadd(dz.fmul(dz)).fadd(dy.fmul(dy));
            if !sq.fcom(x(SIXTEEN_AT_86F85C.get())).test_any(0x41) {
                set_fl(fl() | 4);
            }
            return sub().into();
        }
        if task_get_type(sub().into()) != 0x2D5 {
            return sub().into();
        }

        let now = g::<u32>(0xB7_CB84).read();
        if g::<u32>(0xB6_F0D8).read() == 1 {
            let f = fl();
            let r = sub();
            self.last_saved_time().write(now as i32);
            self.current_timer().write(0x1f40);
            set_fl((f & 0xFEFF) | 0x880);
            return r.into();
        }
        let mut v = [0u32; 3];
        let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
        vector_mul_scalar(vp, rd::<GPtr<u8>>(client().into(), 0x58C).byte_add(0x44), 50.0);
        let slow = below(vector_magnitude_sqr_x(vp), NINE_SIXTEENTHS.get());
        if !slow || self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::B08) {
            self.flags_2c().byte_remove(TaskComplexProstituteSolicitFlags::B08);
            self.last_saved_time().write(now as i32);
        }
        let wanted = find_player_wanted(-1);
        if now > (self.next_time_to_check_for_secluded_place().read() as u32) {
            self.flags_2c().byte_remove(TaskComplexProstituteSolicitFlags::PEDS_CAN_POTENTIALLY_SEE_THIS | TaskComplexProstituteSolicitFlags::PEDS_CAN_SEE_THIS | TaskComplexProstituteSolicitFlags::COPS_CAN_SEE_THIS);
            self.next_time_to_check_for_secluded_place().write(now.wrapping_add(1000) as i32);
            let list = intel_get_ped_entities(ped.intelligence().read());
            for i in 0..16isize {
                let e = rd::<GPtr<u8>>(list, i * 4);
                let c = client();
                if e.is_null() || e == c.ptr() || rd::<u32>(e, 0x598) == 0x16 {
                    continue;
                }
                let mut d = [0u32; 3];
                let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
                vector_sub(dp, pos(e), pos(ped.into()));
                let sq = vector_magnitude_sqr_x(dp);
                if below(sq, FIFTY_SIX_POINT_25.get()) {
                    self.flags_2c().byte_insert(TaskComplexProstituteSolicitFlags::PEDS_CAN_SEE_THIS);
                }
                if below(sq, FOUR_HUNDRED_AT_86F850.get()) {
                    self.flags_2c().byte_insert(TaskComplexProstituteSolicitFlags::PEDS_CAN_POTENTIALLY_SEE_THIS);
                }
                if rd::<u32>(e, 0x598) != 6
                    || !self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::SEX_PROCESS_STARTED)
                    || wanted.is_null()
                    || rd::<i32>(wanted, 0x2C) >= 1
                {
                    continue;
                }
                let veh = rd::<GPtr<u8>>(c.into(), 0x58C);
                let saved = rd::<u32>(veh, 0x1C) & 1;
                wr::<u32>(veh, 0x1C, rd::<u32>(veh, 0x1C) & !1);
                let seen = world_get_is_line_of_sight_clear(pos(e), pos(client().into()), 1, 1, 0, 1, 0, 1, 0);
                let veh = rd::<GPtr<u8>>(client().into(), 0x58C);
                let f = rd::<u32>(veh, 0x1C);
                wr::<u32>(veh, 0x1C, f ^ ((saved ^ f) & 1));
                if seen != 0 {
                    self.flags_2c().byte_insert(TaskComplexProstituteSolicitFlags::COPS_CAN_SEE_THIS);
                }
            }
        }

        let f = fl();
        if f & 1 != 0 {
            if slow && now.wrapping_sub(self.last_saved_time().read() as u32) > 4000 {
                if f & 8 == 0 {
                    set_fl((f & 0xFFFE) | 2);
                    self.last_payment_time().write(now as i32);
                    message(0x86_FC60, 2000);
                } else if f & 0x1000 == 0 {
                    message(0x86_FC58, 3000);
                    let r = sub();
                    self.flags_2c().byte_insert(TaskComplexProstituteSolicitFlags::SECLUDED_PLACE_MESSAGE_SHOWN);
                    return r.into();
                }
            }
            return sub().into();
        }
        if f & 2 == 0 {
            return sub().into();
        }
        if f & 0x40 != 0 {
            set_fl(f & 0xFFBF);
            self.current_timer().write(0x3a98);
            stats_increment_stat(0xBE, 1.0);
        }
        let stop = pad_get_accelerate(pad) as i16 != 0 || pad_get_brake(pad) as i16 != 0;
        let mut r = at_site(0x66_6EA5, rand) as u32;
        let mut cop = false;
        if self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::COPS_CAN_SEE_THIS) && !wanted.is_null() && rd::<i32>(wanted, 0x2C) < 1 {
            wanted_set_wanted_level(find_player_wanted(-1), 1);
            cop = true;
        }

        if stop || self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::PEDS_CAN_SEE_THIS) || cop {
            self.last_saved_time().write(now as i32);
            let f = (fl() & 0xFFFD) | 0x801;
            set_fl(f);
            let low = self.current_timer().read() < 3000;
            if stop {
                if r < 0x1FFF_FFFF || low {
                    set_fl(f | 4);
                    self.current_timer().write(0);
                    message(0x86_FC3C, 3000);
                    return sub().into();
                }
            } else {
                if low {
                    set_fl(f | 4);
                    let s = sub();
                    self.current_timer().write(0);
                    return s.into();
                }
                message(0x86_FC58, 3000);
            }
            let s = sub();
            self.current_timer().write(0x1f40);
            return s.into();
        }

        let n = (self.vehicle_movement_timer().read() as u16).wrapping_sub(dt as u16);
        self.vehicle_movement_timer().write(n as i16);
        if n as i16 <= 0 {
            let mut rf = general_random_float_in_range_x(-0.5, -0.9).to_f32();
            let a = self.current_timer().read();
            if a > 10000 {
                self.vehicle_movement_timer().write(0x352);
            } else if a > 5000 {
                self.vehicle_movement_timer().write(0x1c2);
            } else if a > 1000 {
                self.vehicle_movement_timer().write(120);
            } else {
                rf = x(rf).fmul_m(rdata::HALF.get()).to_f32();
                self.vehicle_movement_timer().write(0x352);
                pad_start_shake(pad_get_pad(0), 1000, 0x78, 0);
            }
            let c = client();
            let veh = rd::<GPtr<u8>>(c.into(), 0x58C);
            let vp = pos(veh);
            let (vx, vy) = (rd::<f32>(vp, 0), rd::<f32>(vp, 4));
            let cp = pos(c.into());
            let (cx, cy) = (rd::<f32>(cp, 0), rd::<f32>(cp, 4));
            let cm = rd::<f32>(c.into(), 0x8C);
            let vm = x(rd::<f32>(veh, 0x8C)).fmul_m(ONE_FIFTEENTH.get()).to_f32();
            let lo = X87::from_f64_exact(min_f(150.0f32.to_bits(), vm.to_bits()).to_f64()).to_f32();
            let m = X87::from_f64_exact(max_f(lo, cm).to_f64());
            let side = r & 1 != 0;
            let ty = if side { cy } else { rd::<f32>(pos(ped.into()), 4) };
            let dy = x(ty).fsub_m(vy).to_f32();
            let tx = if side { cx } else { rd::<f32>(pos(ped.into()), 0) };
            let dx = x(tx).fsub_m(vx).to_f32();
            let fz = m.fmul_m(rf).to_f32();
            physical_apply_turn_force(veh, 0.0, 0.0, fz, dx, dy, 0.0);
            vehicle_audio_add_audio_event(rd::<GPtr<u8>>(client().into(), 0x58C).byte_add(0x138), 0x6C, 0.0);
            if self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::B10) && r > 0x0FFF_FFFF {
                r &= 0xFFFF;
                ped_say(ped.into(), if r < 0xFF { 0x70 } else { 0x74 }, 0, 0.5, 0, 0, 0);
            }
        }

        let n = (self.current_timer().read() as u16).wrapping_sub(dt as u16);
        self.current_timer().write(n as i16);
        if n as i16 <= 0 {
            self.current_timer().write(0xbb8);
            set_fl((fl() & 0xFFFD) | 4);
        }
        if now.wrapping_sub(self.last_payment_time().read() as u32) <= 1000 {
            return sub().into();
        }
        self.last_payment_time().write(now as i32);
        let pi = player_ped_get_player_info(client().into());
        if g::<u8>(0x96_918A).read() != 0 {
            wr::<i32>(pi, 0xB8, rd::<i32>(pi, 0xB8).wrapping_add(2));
        } else {
            let money = rd::<i32>(pi, 0xB8);
            if money >= 2 {
                wr::<i32>(pi, 0xB8, money - 2);
                stats_increment_stat(0x21, 2.0);
                ped.money_count().write(((ped.money_count().read() as u16).wrapping_add(1)) as i16);
            } else {
                wr::<i32>(pi, 0xB8, 0);
                self.current_timer().write(0);
                set_fl((fl() & 0xFFFD) | 4);
                messages_clear_messages(0);
                message(0x86_FC44, 2000);
                message(0x86_FC3C, 3000);
            }
        }
        if self.flags_2c().byte_intersects(TaskComplexProstituteSolicitFlags::VEHICLE_SHIFTED) {
            return sub().into();
        }
        player_info_add_health(pi, 2);
        sub().into()
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_PROSTITUTE_SOLICIT_IS_TASK_VALID,
    HOOK_TASK_COMPLEX_PROSTITUTE_SOLICIT_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_PROSTITUTE_SOLICIT_CONTROL_SUB_TASK,
];
