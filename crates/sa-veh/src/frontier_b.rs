//! Vehicle functions on the phase B frontier: `CQuadBike`'s constructor,
//! `CAutomobile::SetupDamageAfterLoad`, `BreakTowLink`, `GetTowBarPos`, `CTrain::GetDooorAngleOpenRatioU32` and
//! `CHeli::TestSniperCollision`. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use crate::rdata::{HALF_8710AC, MINUS_ONE_POINT_05, MINUS_HALF_87109C, MINUS_THREE_FIFTHS};
use sa_core::rdata::{HALF, ONE, ZERO, ONE_TWENTIETH, ONE_TENTH, FOUR_FIFTHS};
use sa_core::view::View;
use crate::views::{Automobile, QuadBike, Train};
use sa_world::views::VehicleKind;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{automobile_ctor, automobile_setup_suspension_lines, car_set_panel_damage as set_bumper_damage};
use crate::common::{f32_of, g, rand_at, rd, wr, x, xi};
use crate::mvpd_v2::ride_anim_data_ctor;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::{automobile_set_panel_damage, dist_to_line, entity_clean_up_old_reference, set_door_damage};
use sa_core::bindings::find_player_ped;
use sa_rwcore::bindings::frame_get_ltm;
use sa_stream::bindings::ped_is_player;
use sa_world::views::Vehicle;
use sa_core::views::Vector;
use crate::globals::HOIST_DOWN_LIMIT;

orig! {
    fn v_get_door_angle_open_ratio(v: GPtr<u8>, door: u32) -> f64 = thiscall vslot 0x78 => unported;
    fn v_blow_up_car(v: GPtr<u8>, damager: GPtr<u8>, hide: u32) = thiscall vslot 0xA4 => unported;
}

fn model_info_ptr(model: i32) -> GPtr<u8> {
    g::<GPtr<u8>>(0xA9_B0C8 + 4 * model as usize).read()
}

#[hook]
impl QuadBike {
    #[hook(addr = 0x6CE370, conv = thiscall, name = "CQuadBike::Constructor", expect = "6A FF E9 B1 9C D3 FF",
           this = "CQuadBike", route = "L2", hazards = "heap-writes")]
    pub fn constructor(self, mi: i32, created_by: u32) -> GPtr<u8> {
        automobile_ctor(self.into(), mi as u32, created_by, 0);
        self.vtable().write(0x87_1AE8);
        ride_anim_data_ctor(self.ptr().byte_add(0x98C));
        let info = model_info_ptr(mi);
        self.ride_anim_data().anim_group().write(0xa);
        self.handling().bits().write((u32::from(rd::<u8>(info, 0x4A)) << 6).wrapping_add(0xC3_491C));
        self.sub_kind().write(VehicleKind::from_raw(2_i32));
        self.field_9_a8().at(1).write(0.0);
        self.field_9_a8().at(2).write(0.0);
        self.field_9_a8().at(3).write(0.0);
        self.field_9_a8().at(0).write(1.0);
        automobile_setup_suspension_lines(self.into());
        self.quad_flags().write(self.quad_flags().read() & 0xFE);
        self.steer_angle().write(0.0);
        self.into()
    }
}

#[hook]
impl Automobile {
    /// Each present part gets its damage state re-applied (`flying` false): bumpers 5 (+0x678) and
    /// 6 (+0x67C), doors 0..5 (+0x688, +0x68C, +0x670, +0x668, +0x674, +0x66C, interleaved as the
    /// original orders them), panels 0 (+0x684) and 1 (+0x680).
    #[hook(addr = 0x6B3E90, conv = thiscall, name = "CAutomobile::SetupDamageAfterLoad", expect = "56 8B F1 8B 86 78 06 00 00",
           this = "CAutomobile", route = "L2", hazards = "heap-writes")]
    pub fn setup_damage_after_load(self) {
        let has = |o: isize| rd::<u32>(self.ptr(), o) != 0;
        if has(0x678) {
            set_bumper_damage(self.into(), 5, 0);
        }
        if has(0x688) {
            set_door_damage(self.into(), 0, 0);
        }
        if has(0x67C) {
            set_bumper_damage(self.into(), 6, 0);
        }
        for (o, door) in [(0x68C, 1), (0x670, 2), (0x668, 3), (0x674, 4), (0x66C, 5)] {
            if has(o) {
                set_door_damage(self.into(), door, 0);
            }
        }
        if has(0x684) {
            automobile_set_panel_damage(self.into(), 0, 0);
        }
        if has(0x680) {
            automobile_set_panel_damage(self.into(), 1, 0);
        }
    }

    /// The tractor link (+0x4C4) and its back link (+0x4C8 of the tractor) cleaned up and cleared;
    /// then, only for a trailer status (byte +0x36 >> 3 of 10 or 11): with a driver (+0x460) the
    /// status becomes 0 for a player and 3 otherwise; without one 5 (wrecked) when the health
    /// (+0x4C0) is below 1.0, else 4 (abandoned); AL = 1. Other statuses: AL = 0.
    #[hook(addr = 0x6A4400, conv = thiscall, name = "CAutomobile::BreakTowLink", expect = "56 8B F1 8B 86 C4 04 00 00",
           this = "CAutomobile", route = "L2", hazards = "none")]
    pub fn break_tow_link(self) -> u8 {
        let link = self.ptr().byte_add(0x4C4);
        let tractor: GPtr<u8> = rd(link, 0);
        if !tractor.is_null() {
            let back = tractor.byte_add(0x4C8);
            let t: GPtr<u8> = rd(back, 0);
            if !t.is_null() {
                entity_clean_up_old_reference(t.into(), back);
                wr::<u32>(rd::<GPtr<u8>>(link, 0), 0x4C8, 0);
            }
            entity_clean_up_old_reference(rd(link, 0), link);
            wr::<u32>(link, 0, 0);
        }
        let st = rd::<u8>(self.ptr(), 0x36);
        if st >> 3 != 0xA && st >> 3 != 0xB {
            return 0;
        }
        let driver = self.driver().get();
        if !driver.is_null() {
            if ped_is_player(driver.into()) != 0 {
                wr::<u8>(self.ptr(), 0x36, self.info().kind().get());
            } else {
                self.info().status().set(3);
            }
            return 1;
        }
        let below = !x(self.health().read()).fcom(x(ONE.get())).test_parity(5);
        wr::<u8>(self.ptr(), 0x36, (st & 7) | if below { 0x28 } else { 0x20 });
        1
    }
}

#[hook]
impl Train {
    #[hook(addr = 0x6F5930, conv = thiscall, name = "CTrain::GetDooorAngleOpenRatioU32", expect = "8B 44 24 04 D9 05 50 8B 85 00",
           this = "CTrain", route = "L2", hazards = "none")]
    pub fn get_door_angle_open_ratio_u32(self, door: u32) -> f64 {
        let d = match door {
            8 => 3,
            9 => 5,
            0xA => 2,
            0xB => 4,
            _ => return f64::from(ZERO.get()),
        };
        v_get_door_angle_open_ratio(self.into(), d)
    }
}

#[hook]
impl Automobile {
    /// Otherwise, with `always`: `(0, -0.5 + min.y, 0.5 - [+0x898])` through the matrix; else
    /// false.
    #[hook(addr = 0x6AF250, conv = thiscall, name = "CAutomobile::GetTowBarPos", expect = "66 8B 41 22 83 EC 0C",
           this = "CAutomobile", route = "L2", hazards = "none")]
    pub fn get_tow_bar_pos(self, out: GPtr<u8>, always: u32, trailer: GPtr<u8>) -> u8 {
        let vector = Vector::from(out);
        let vehicle = Vehicle::from(trailer);
        let model = self.model_index().read() as i16;
        let min_y = || {
            let col: GPtr<u8> = rd(model_info_ptr(i32::from(self.model_index().read() as i16)), 0x14);
            rd::<f32>(col, 4)
        };
        let finish = |z: sa_math::x87::X87| {
            wr(out, 8, z.fsub_m(self.front_height_above_road().read()).to_f32());
            let mut tmp = [0u32; 3];
            let tp: GPtr<u8> = GPtr::from_raw(tmp.as_mut_ptr()).cast();
            let r = matrix_mul_vec(tp, self.matrix().get().ptr(), out);
            for o in [0, 4, 8] {
                wr::<u32>(out, o, rd(r, o));
            }
            1u8
        };
        let arm_z = || {
            let a = xi(i32::from(self.misc_component_angle().read())).fdiv(xi(i32::from(HOIST_DOWN_LIMIT.get())));
            a.fsubr_m(ONE.get()).fmul_m(HALF_8710AC.get()).fadd_m(HALF.get())
        };
        if model == 0x20D || model == 0x213 {
            let k = if model == 0x213 {
                if !trailer.is_null() && vehicle.sub_kind().raw().read() as u32 == 0xB && vehicle.model_index().read() as i16 != 0x262 {
                    return 0;
                }
                MINUS_THREE_FIFTHS.get()
            } else {
                if !trailer.is_null() && vehicle.sub_kind().raw().read() as u32 == 0xB {
                    return 0;
                }
                MINUS_ONE_POINT_05.get()
            };
            vector.x().write(0.0);
            wr(out, 4, x(k).fadd_m(min_y()).to_f32());
            return finish(arm_z());
        }
        let tm = |t: GPtr<u8>| rd::<i16>(t, 0x22);
        let hitch = matches!(model, 0x202 | 0x203 | 0x193 | 0x24F)
            || (model == 0x228 && !trailer.is_null() && tm(trailer) == 0x263)
            || (matches!(model, 0x1E5 | 0x247 | 0x25E | 0x25F)
                && !trailer.is_null()
                && matches!(tm(trailer), 0x25E..=0x260));
        if hitch {
            let frame: GPtr<u8> = self.car_nodes().at(20).read().into();
            if !frame.is_null() {
                let ltm = frame_get_ltm(frame);
                for o in [0, 4, 8] {
                    wr::<u32>(out, o, rd(ltm, 0x30 + o));
                }
                return 1;
            }
        }
        if always as u8 == 0 {
            return 0;
        }
        vector.x().write(0.0);
        wr(out, 4, x(MINUS_HALF_87109C.get()).fadd_m(min_y()).to_f32());
        finish(x(HALF.get()))
    }
}

/// Only when the shot's z extent is below half its length (`dz < |end - start| * 0.5`, x87); each
/// of the two police / news helis (0xC1C964, 0xC1C968) not flagged +0x40 bit 0x40000 whose pilot
/// point `matrix * (-0.43, 1.49, 1.5)` lies within 0.8 of the shot line is hit: +0x8AC = `(rand() <
/// 0x3FFF) * 0.1 - 0.05`, `BlowUpCar(FindPlayerPed(-1), false)`, +0x9B9 = 0; AL = 1 when any was
/// hit. The original keeps the rand flag in its `end` argument slot.
#[hook(addr = 0x6C6890, conv = cdecl, name = "CHeli::TestSniperCollision", expect = "83 EC 18 53 55",
       route = "L2", hazards = "heap-writes,stack-residue,x87-transcendental",
       note = "rand site 0x6C6953; the rand flag goes to its own end argument slot")]
pub fn heli_test_sniper_collision(start: GPtr<u8>, end: GPtr<u8>) -> u8 {
    let dx = x(rd(end, 0)).fsub_m(rd(start, 0)).to_f32();
    let dy = x(rd(end, 4)).fsub_m(rd(start, 4)).to_f32();
    let dz = x(rd(end, 8)).fsub_m(rd(start, 8));
    let len = dz.fmul(dz).fadd(x(dx).fmul_m(dx)).fadd(x(dy).fmul_m(dy)).fsqrt().fmul_m(HALF.get());
    if dz.fcom(len).test_parity(5) {
        return 0;
    }
    let mut hit = 0u8;
    for slot in [0xC1_C964usize, 0xC1_C968] {
        let h = g::<GPtr<u8>>(slot).read();
        if h.is_null() || rd::<u32>(h, 0x40) & 0x4_0000 != 0 {
            continue;
        }
        let mut off = [0xBEDC_28F6u32, 0x3FBE_B852, 0x3FC0_0000];
        let mut p = [0u32; 3];
        let pp: GPtr<u8> = GPtr::from_raw(p.as_mut_ptr()).cast();
        matrix_mul_vec(pp, rd(h, 0x14), GPtr::from_raw(off.as_mut_ptr()).cast());
        let d = dist_to_line(start, end, pp);
        if d.fcom(x(FOUR_FIFTHS.get())).test_parity(5) {
            continue;
        }
        let r = i32::from(rand_at(0x6C_6953) < 0x3FFF);
        let h = g::<GPtr<u8>>(slot).read();
        wr(h, 0x8AC, f32_of(xi(r).fmul_m(ONE_TENTH.get()).fsub_m(ONE_TWENTIETH.get())));
        let h = g::<GPtr<u8>>(slot).read();
        v_blow_up_car(h, find_player_ped(-1), 0);
        wr::<u8>(g::<GPtr<u8>>(slot).read(), 0x9B9, 0);
        hit = 1;
    }
    hit
}

pub const HOOKS: &[HookReg] = &[
    HOOK_QUAD_BIKE_CONSTRUCTOR,
    HOOK_AUTOMOBILE_SETUP_DAMAGE_AFTER_LOAD,
    HOOK_AUTOMOBILE_BREAK_TOW_LINK,
    HOOK_TRAIN_GET_DOOR_ANGLE_OPEN_RATIO_U32,
    HOOK_AUTOMOBILE_GET_TOW_BAR_POS,
    HOOK_HELI_TEST_SNIPER_COLLISION,
];
