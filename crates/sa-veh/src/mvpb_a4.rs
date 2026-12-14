//! Vehicle functions on the MVP call path. Ported from
//! the 1.0 US bytes; gta-reversed and docs/re/specs/VEH as reading aids. Where they differ, the bytes
//! win.

use sa_core::views::{PhysicalFlags};
use crate::rdata::{ONE_AND_A_HALF_871328, TWO_THIRDS, ONE_FIFTH_871310, THREE_TENTHS_871324};
use sa_core::rdata::{FORTY, HALF, ONE, ONE_SIXTH, ONE_TWELFTH, QUARTER, TWENTY_FIVE, ONE_FIFTH, TWO_FIFTHS};
use sa_core::views::{Entity};
use sa_core::view::View;
use crate::views::{Bike};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{f32_of, rd, x, xi};

use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::vector_dot_product;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::get_percentage_progress;
use sa_world::bindings::player_set_wanted_level_no_drop;
use crate::bindings::damage_knock_off_rider;
use sa_world::bindings::ped_say;

use sa_math::fpu::st0;

use sa_math::fpu::gt;

use sa_math::fpu::lt;

pub fn fpv() -> GPtr<u8> {
    sa_world::world::common::find_player_vehicle(-1, 0)
}

#[hook]
impl Bike {
    /// `d` = the raw intensity (halved for a player-status bike when the game progress is not below
    /// 100); side stand cleared when d > 20; `DamageKnockOffRider(this, +0xD8, +0xF8, +0xDC,
    /// &+0xEC, &+0xE0)`; a vehicle damager becomes the last damage entity (weapon 49, reference
    /// registered). Finally below 250 health the engine catches fire once (+0x614 bit 6,
    /// `m_BlowUpTimer` = 0, `m_Damager` = the damager, reference registered).
    #[hook(addr = 0x6B8EC0, conv = thiscall, name = "CBike::VehicleDamage", this = "CBike", expect = "51 D9 44 24 08 56",
           route = "L2", hazards = "heap-writes",
           note = "the original keeps d/d2 in its intensity argument slot (entry esp+4); the port uses a local")]
    pub fn vehicle_damage(self, intensity: f32, _component: u32, _damager: GPtr<u8>, _coors: GPtr<u8>, _dir: GPtr<u8>, _weapon: u32) {
        if gt(x(intensity), x(0.0)) {
            return;
        }
        if lt(x(self.damage_intensity().read()), x(1.0)) {
            return;
        }
        if !self.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
            return;
        }
        let mut d = self.damage_intensity().read();
        if self.info().status().get() == 0 && !lt(st0(get_percentage_progress().to_f64()), x(100.0)) {
            d = f32_of(x(d).fmul_m(HALF.get()));
        }
        let cl = self.bike_flags().read().bits();
        if cl & 0x10 != 0 && gt(x(d), x(20.0)) {
            self.bike_flags().write(BikeFlags::from_bits_retain(cl & 0xEF));
        }
        damage_knock_off_rider(
            self.into(),
            self.damage_intensity().read().to_bits(),
            u32::from(self.piece_type().read()),
            GPtr::<u8>::from(self.damage_entity().read()),
            self.ptr().byte_add(0xEC),
            self.ptr().byte_add(0xE0),
        );
        let dmg: Entity = self.damage_entity().get();
        if !dmg.is_null() && rd::<u8>(dmg.into(), 0x36) & 7 == 2 {
            self.last_weapon_damage_type().write(0x31);
            self.last_damage_entity().set(dmg);
            entity_register_reference(dmg, self.ptr().byte_add(0x50C));
        }
        if self.physical_flags().read().contains(PhysicalFlags::COLLISION_PROOF) {
            return;
        }
        let dmg: Entity = self.damage_entity().get();
        if !dmg.is_null() && rd::<u8>(dmg.into(), 0x36) & 7 == 1 {
            let up = GPtr::<u8>::from(self.matrix().read()).byte_add(0x20);
            if gt(st0(vector_dot_product(self.ptr().byte_add(0xE0), up).to_f64()), x(f32::from_bits(0x3F19_999A))) {
                return;
            }
        }
        if gt(x(d), x(25.0)) && self.info().status().get() != 5 {
            if self.vehicle_flags().byte_intersects(VehicleFlags::IS_LAW_ENFORCER)
                && !fpv().is_null()
                && GPtr::<u8>::from(self.damage_entity().read()) == fpv()
                && self.info().status().get() != 4
            {
                let pv = fpv();
                let mine = f32_of(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(self.ptr().byte_add(0x44)))));
                if !lt(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(pv.byte_add(0x44)))), x(mine))
                    && gt(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(fpv().byte_add(0x44)))), x(f32::from_bits(0x3DCC_CCCD)))
                {
                    player_set_wanted_level_no_drop(find_player_ped(-1), 1);
                }
            }
            let d2x = x(d).fsub_m(TWENTY_FIVE.get()).fmul_m(rd::<f32>(Vehicle::from(self).handling_data().read(), 0xC8));
            let d2 = f32_of(d2x);
            if gt(d2x, x(0.0)) {
                if gt(x(d2), x(5.0)) && !GPtr::<u8>::from(self.driver().read()).is_null() {
                    let e: Entity = self.damage_entity().get();
                    if !e.is_null()
                        && rd::<u8>(e.into(), 0x36) & 7 == 2
                        && !(fpv() == self.ptr() && rd::<u8>(e.into(), 0x4A4) == 2)
                        && !rd::<GPtr<u8>>(e.into(), 0x460).is_null()
                    {
                        ped_say(GPtr::<u8>::from(self.driver().read()), 0x42, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
                    }
                }
                let old = self.health().read();
                let less = self.vehicle_flags().byte_intersects(VehicleFlags::TAKE_LESS_DAMAGE);
                let k = if fpv() == self.ptr() {
                    if less { x(d2).fmul_m(ONE_SIXTH.get()) } else { x(d2).fmul_m(HALF.get()) }
                } else if less {
                    x(d2).fmul_m(ONE_TWELFTH.get())
                } else {
                    let e: Entity = self.damage_entity().get();
                    if !e.is_null() && e == fpv() {
                        x(d2).fmul_m(TWO_THIRDS.get())
                    } else {
                        x(d2).fmul_m(QUARTER.get())
                    }
                };
                self.health().write(f32_of(k.fsubr_m(self.health().read())));
                if x(self.health().read()).fcom(x(1.0)).test_parity(0x41) {
                    // greater or unordered: no clamp
                } else if gt(x(old), x(1.0)) {
                    self.health().write(1.0);
                }
            }
        }
        if lt(x(self.health().read()), x(250.0)) {
            let al = self.bike_flags().read().bits();
            if al & 0x40 == 0 {
                let e: Entity = self.damage_entity().get();
                self.bike_flags().write(BikeFlags::from_bits_retain(al | 0x40));
                self.blow_up_timer().write(0.0);
                self.damager().set(e);
                if !e.is_null() {
                    entity_register_reference(e, self.ptr().byte_add(0x800));
                }
            }
        }
    }
}

use sa_world::bindings::get_adhesion_group;
use crate::views::BikeFlags;
use sa_world::views::VehicleFlags;

/// CRT `floor` (0x8219F0, catalogue-excluded) of the double the original stores with `fstp qword`.
fn x87_floor(v: X87) -> X87 {
    X87::from_f64_exact(sa_stream::modelinfo::vehicle::floor_f64(v.to_f64()))
}

fn compression(this: GPtr<u8>, l: isize) -> X87 {
    let bike = Bike::from(this);
    x(bike.line_length().at(l as usize).read())
        .fsub_m(bike.suspension_length().at(l as usize).read())
        .fdiv_m(bike.line_length().at(l as usize).read())
}

#[hook]
impl Bike {
    /// `spd = |moveSpeed . forward|` (z, y, x order) as f32; per wheel i (lines a, b = 0, 1 / 2,
    /// 3): missing (+0x65C[i] == 2) -> both ratios (+0x710) 1; burst (1) -> `rand()` (site
    /// 0x6B69F8) decides `ftol(R * ((u16) ftol(spd * 40) + 98)) < 100`, then both ratios `min1(t +
    /// ratio)` with `t` = 0.2 * the compression of line a; otherwise, when a line with ratio < 1 is
    /// on rail track (surface B 0xB2, colpoints +0x683 stride 0x2C): a wheel-rotation bump test
    /// (`per = 1 / (1.5 / (wheelSize * 0.5) [* spd / 0.3 when spd > 0.3])`, `f1 = frac(per * rot)`,
    /// `f2 = frac((timeStep * angVel + rot) * per)`, bump on a wrap) lowers both ratios by 0.3 *
    /// the compression of line a (floored at 0.2). Those three cases clear the lines' soft flags (a
    /// rail-test miss does not).
    #[hook(addr = 0x6B6950, conv = thiscall, name = "CBike::DoBurstAndSoftGroundRatios", this = "CBike", expect = "55 8B EC 83 E4 F8 83 EC 18",
           route = "L2", hazards = "heap-writes")]
    pub fn do_burst_and_soft_ground_ratios(self) {
        let mi = crate::common::model_info((self.model_index().read() as i16) as i32);
        let fwd = GPtr::<u8>::from(self.matrix().read()).byte_add(0x10);
        let spd = f32_of(
            x(self.move_speed().z().read())
                .fmul_m(rd::<f32>(fwd, 8))
                .fadd(x(self.move_speed().y().read()).fmul_m(rd::<f32>(fwd, 4)))
                .fadd(x(self.move_speed().x().read()).fmul_m(rd::<f32>(fwd, 0)))
                .fabs(),
        );
        let mut soft = [1u8; 4];
        let ratio = |l: isize| self.wheel_ratios().at(l as usize).read();
        let set_ratio = |l: isize, v: X87| self.wheel_ratios().at(l as usize).write(f32_of(v));
        let one = x(1.0);
        for i in 0..2isize {
            let (a, b) = if i == 0 { (0, 1) } else { (2, 3) };
            let status = rd::<u8>(self.ptr(), 0x65C + i);
            if status == 2 {
                set_ratio(a, one);
                set_ratio(b, one);
            } else if status == 1 {
                let r = crate::common::rand_frac(crate::common::rand_at(0x6B69F8));
                let n = crate::common::ftol32(x(spd).fmul_m(FORTY.get()));
                let m = (n as u32 & 0xFFFF) as i32 + 0x62;
                let q = crate::common::ftol32(r.fmul(xi(m)));
                if q < 100 {
                    let t = compression(self.into(), a).fmul_m(ONE_FIFTH_871310.get());
                    let v = t.fadd_m(ratio(a));
                    set_ratio(a, if lt(v, one) { v } else { one });
                    let v = t.fadd_m(ratio(b));
                    set_ratio(b, if lt(v, one) { v } else { one });
                }
            } else {
                let rail = |l: isize| lt(x(ratio(l)), one) && self.wheel_col_points().at(l as usize).surface_type_b().read() == 0xB2;
                if !rail(a) && !rail(b) {
                    continue;
                }
                let w = rd::<f32>(mi, if i == 0 { 0x40 } else { 0x44 });
                let mut v = x(w).fmul_m(HALF.get()).fdivr_m(ONE_AND_A_HALF_871328.get());
                let c03 = f32::from_bits(0x3E99_999A);
                if gt(x(spd), x(c03)) {
                    v = v.fmul(x(spd).fdiv_m(c03));
                }
                let per = f32_of(x(1.0).fdiv(v));
                let rot = self.wheel_pitch_angles().at(i as usize).read();
                let x1 = x(per).fmul_m(rot);
                let f1 = f32_of(x87_floor(x1).fsubr_m(f32_of(x1)));
                let x2 = x(g_f32(0xB7CB5C)).fmul_m(self.wheel_angular_velocity().at(i as usize).read()).fadd_m(rot).fmul_m(per);
                let f2 = x87_floor(x2).fsubr_m(f32_of(x2));
                let av = x(self.wheel_angular_velocity().at(i as usize).read());
                let bump = (gt(av, x(0.0)) && lt(f2, x(f1))) || (lt(av, x(0.0)) && gt(f2, x(f1)));
                if bump {
                    let t = compression(self.into(), a).fmul_m(THREE_TENTHS_871324.get());
                    let lo = x(ONE_FIFTH.get());
                    let v = x(ratio(a)).fsub(t);
                    set_ratio(a, if gt(v, lo) { v } else { lo });
                    let v = t.fsubr_m(ratio(b));
                    set_ratio(b, if gt(v, lo) { v } else { lo });
                }
            }
            soft[a as usize] = 0;
            soft[b as usize] = 0;
        }
        for j in 0..4isize {
            if soft[j as usize] == 0 || !lt(x(ratio(j)), one) {
                continue;
            }
            let surf = u32::from(self.wheel_col_points().at(j as usize).surface_type_b().read());
            if get_adhesion_group(GPtr::from_addr(0xB79538), surf) != 4 || self.model_index().read() == 0x1B0 {
                continue;
            }
            let flags = self.handling_flags_int_value().read() as u32;
            let k = if flags & 0x20_0000 != 0 {
                f32::from_bits(0x3DCC_CCCD)
            } else if flags & 0x10_0000 != 0 {
                f32::from_bits(0x3E19_999A)
            } else {
                0.25
            };
            let c07 = f32::from_bits(0x3F33_3333);
            let mut s = x(spd)
                .fdiv_m(f32::from_bits(0x3E99_999A))
                .fmul_m(c07)
                .fsubr_m(ONE.get())
                .fsub(x(g_f32(0xC81308)).fmul_m(c07));
            let c04 = x(TWO_FIFTHS.get());
            if gt(c04, s) {
                s = c04;
            }
            let u = compression(self.into(), j);
            let v = x(k).fmul(u.fmul(s)).fadd_m(ratio(j));
            set_ratio(j, v);
            if gt(v, one) {
                self.wheel_ratios().at(j as usize).write(1.0);
            }
        }
    }
}

fn g_f32(addr: usize) -> f32 {
    crate::common::g::<f32>(addr).read()
}

pub const HOOKS: &[HookReg] = &[HOOK_BIKE_VEHICLE_DAMAGE, HOOK_BIKE_DO_BURST_AND_SOFT_GROUND_RATIOS];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
