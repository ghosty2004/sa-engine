//! `CAutomobile::VehicleDamage`, the collision / weapon damage
//! entry of every four-wheeled vehicle. Ported from the 1.0 US bytes; gta-reversed as a structural
//! guide only. Where they differ, the bytes win (noted on the hook).

use sa_core::views::{PhysicalFlags};
use crate::rdata::{ONE_OVER_1500, TWO_THIRDS, ZERO_POINT_333};
use sa_core::rdata::{EIGHT_HUNDRED, FIFTEEN, FOUR, HALF, HUNDRED, ONE_TWELFTH, QUARTER, SEVEN, THIRTY, TWENTY_FIVE, THREE_FIFTHS};
use sa_core::views::{MatrixLink};
use crate::views::{AutomobileFlags};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_world::world::common::{find_player_ped, find_player_vehicle};

use crate::common::{ftol32, g, rand_at, rd, wr, x};

use sa_world::bindings::dm_get_panel_status as get_panel_status;
use crate::bindings::get_light_status;
use sa_input::bindings::get_pad;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::audio_add_event as add_audio_event;
use sa_world::bindings::event_group_add;
use sa_world::bindings::event_vehicle_damage_dtor;
use sa_world::bindings::get_percentage_progress;
use sa_world::bindings::get_vehicle_type_for_audio;
use sa_world::bindings::interesting_events_add;
use sa_world::bindings::pad_start_shake as start_shake;
use sa_world::bindings::ped_say;
use sa_world::bindings::player_set_wanted_level_no_drop as set_wanted_level_no_drop;
use crate::bindings::can_vehicle_be_damaged;
use crate::bindings::damage_knock_off_rider;
use crate::bindings::dmg_draw_car_colliding_particles;
use sa_world::bindings::entity_register_reference as register_reference;
use sa_core::bindings::vector_difference;
use sa_world::bindings::vector_sub;
use crate::bindings::apply_damage;
use sa_world::bindings::entity_get_col_model as get_col_model;
use crate::bindings::get_engine_status;
use crate::bindings::pick_random_passenger;
use crate::bindings::set_engine_status;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_core::bindings::vector_dot_product as dot_product;
orig! {
    fn event_vehicle_damage_collision_ctor(ev: GPtr<u8>, v: GPtr<u8>, other: GPtr<u8>, weapon: u32) -> GPtr<u8> = thiscall 0x6A0620 => unported;
    fn react_to_vehicle_damage(v: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x6D5490 => unported;
    fn v_blow_up_car(v: GPtr<u8>, culprit: GPtr<u8>, in_cutscene: u32) = thiscall vslot 0xA4 => unported;
}

const TIME_STEP: usize = 0xB7_CB5C;

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_core::field::gx as gf;

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

/// With `a` at `p + off` (the inlined dot products).
fn dot_at(p: GPtr<u8>, off: isize, v: GPtr<u8>) -> X87 {
    ld(p, off + 8)
        .fmul_m(rd::<f32>(v, 8))
        .fadd(ld(p, off + 4).fmul_m(rd::<f32>(v, 4)))
        .fadd(ld(p, off).fmul_m(rd::<f32>(v, 0)))
}

use sa_world::world::common::entity_type as etype;
use sa_core::timer::TIME_MS;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_world::views::VehicleFlags;
use sa_core::game::CURR_AREA;
use sa_core::views::Entity;

/// The explicit path asks `CanVehicleBeDamaged` instead. Health then drops by `(i - threshold) *
/// collisionDamageMultiplier * 0.6 * factor` (x7 for 0x1AC hit by the player, x30 for
/// 0x1D1/0x1F5/0x234, x15 from a Rhino), scaled 0.5 / 0.1667 (player's car, +0x429 bit 7 = mission
/// vehicle) or 0.0833 / 0.6667 (hit by the player) / 0.25, with the collision event, the drivers'
/// and a random passenger's speech and the interesting event above 5; a car that drops to <= 0 from
/// a positive health keeps 1.0 unless a Rhino (not the player's car) or the cheat 0x969164 with the
/// player's car as damager blows it up.
///
/// The original keeps scratch values in its own argument slots (intensity, component, damager,
/// coors, dir); the port uses locals.
#[hook(addr = 0x6a7650, conv = thiscall, name = "CAutomobile::VehicleDamage", this = "CAutomobile",
       expect = "6A FF 68 D8 7F 84 00",
       route = "split", hazards = "stack-residue,heap-writes",
       recs = "driving,car-ai",
       note = "rand site 0x6A7D76; own argument slots rewritten (damage, component, coors, dir, damager); StartShake's frequency dword carries the damager slot's upper bytes in the original (zero-extended here); the collision event lives on the Rust stack (0x28 bytes, as the original frame)")]
pub fn automobile_vehicle_damage(
    this: Automobile,
    damage: f32,
    component: u32,
    damager_in: GPtr<u8>,
    coors_in: GPtr<u8>,
    dir_in: GPtr<u8>,
    weapon: u32,
) {
    if !this.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
        return;
    }
    let zero = X87::zero();
    // L5c: threshold, L58: factor
    let mut threshold = 25.0f32;
    let mut factor = f32::from_bits(0x3EAA_7EFA);
    let mut dmg = damage;
    let (comp, damager, coors, dir);
    if !x(damage).fcom(zero).test_parity(0x44) {
        // collision path
        threshold = ld(this.into(), 0x8C)
            .fmul_m(ONE_OVER_1500.get())
            .fmul_m(TWENTY_FIVE.get())
            .to_f32();
        dmg = this.damage_intensity().read();
        comp = u32::from(this.piece_type().read());
        damager = GPtr::<u8>::from(this.damage_entity().read());
        coors = this.ptr().byte_add(0xEC);
        dir = this.ptr().byte_add(0xE0);
        factor = 1.0;
        let m: MatrixLink = this.matrix().get();
        if !ge(ld(m.into(), 0x28), zero) && find_player_vehicle(-1, 0) != this.ptr() {
            if this.automobile_flags().read().contains(AutomobileFlags::DOES_NOT_GET_DAMAGED_UPSIDE_DOWN) {
                return;
            }
            let st = this.info().status().get();
            if st == 8 || this.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                return;
            }
            if st != 5 {
                let mut h = ld(this.into(), 0x4C0).fsub(gf(TIME_STEP).fmul_m(FOUR.get()));
                if !le(zero, h) {
                    h = zero;
                }
                this.health().write(h.to_f32());
            }
        }
        if !x(dmg).fcom(zero).test_parity(0x44) {
            return;
        }
        if this.physical_flags().read().contains(PhysicalFlags::COLLISION_PROOF) {
            return;
        }
        if (this.sub_kind().read().into_raw() as u32) == 2
            && damage_knock_off_rider(this.into(), dmg.to_bits(), comp, damager, coors, dir) != 0
        {
            return;
        }
        // 0x6A77D0: forward . dir (kept on the x87 stack)
        let d = dot_at(m.into(), 0x10, dir);
        if this.info().status().get() == 3
            && this.created_by().read() != 2
            && !ge(d, gf(0x8D_31C8).fchs())
            && !le(x(dmg).fdiv_m(this.mass().read()), gf(0x8D_31C4))
        {
            this.auto_pilot().temp_action().write(0x13);
            this.auto_pilot().temp_action_time().write(TIME_MS.get().wrapping_add(4000));
        }
        if (CURR_AREA.get() as u32) != 0 && !le(d.fabs(), gf(0x8D_31C8)) {
            if damager.is_null() {
                return automobile_vehicle_damage_tail(
                    this, dmg, comp, damager, coors, dir, weapon, threshold, factor,
                );
            }
            if etype(damager) == 2 {
                dmg = x(dmg).fmul_m(ZERO_POINT_333.get()).to_f32();
            }
        }
        if damager.is_null() {
            return automobile_vehicle_damage_tail(
                this, dmg, comp, damager, coors, dir, weapon, threshold, factor,
            );
        }
        if etype(damager) == 3 && rd::<u8>(damager, 0x46C) & 1 != 0 {
            let mut out = [0f32; 3];
            let s = scalar_mul_vector(
                GPtr::from_raw(out.as_mut_ptr()).cast(),
                rd::<f32>(damager, 0x4DC),
                rd::<GPtr<u8>>(damager, 0x14).byte_add(0x10),
            );
            let r = X87::from_f64_exact(dot_product(s, dir).to_f64());
            if !ge(r, zero) {
                let v = r.fmul_m(rd::<f32>(damager, 0x8C)).fadd_m(dmg);
                dmg = if le(zero, v) { v.to_f32() } else { 0.0 };
            }
        }
    } else {
        comp = component;
        (damager, coors, dir) = (damager_in, coors_in, dir_in);
        let mut immune = 0u8;
        if can_vehicle_be_damaged(this.into(), damager, weapon, GPtr::from_raw(&mut immune)) == 0 {
            return;
        }
    }
    // 0x6A78F0
    if !damager.is_null() && etype(damager) == 1 {
        let m: MatrixLink = this.matrix().get();
        let up = ld(m.into(), 0x28)
            .fmul_m(rd::<f32>(dir, 8))
            .fadd(ld(m.into(), 0x24).fmul_m(rd::<f32>(dir, 4)))
            .fadd(ld(dir, 0).fmul_m(m.up().x().read()));
        if !le(up, c(0x3F19_999A)) {
            return;
        }
    }
    automobile_vehicle_damage_tail(this, dmg, comp, damager, coors, dir, weapon, threshold, factor)
}

#[allow(clippy::too_many_arguments)]
fn automobile_vehicle_damage_tail(
    this: Automobile,
    mut dmg: f32,
    comp: u32,
    damager: GPtr<u8>,
    coors: GPtr<u8>,
    dir: GPtr<u8>,
    weapon: u32,
    threshold: f32,
    factor: f32,
) {
    let player_status = this.info().status().get() == 0;
    if !player_status {
        if this.physical_flags().read().contains(PhysicalFlags::INVULNERABLE)
            && !damager.is_null()
            && damager != find_player_ped(-1)
            && damager != find_player_vehicle(-1, 0)
        {
            return;
        }
    } else if !X87::from_f64_exact(get_percentage_progress().to_f64())
        .fcom(c(0x42C8_0000))
        .test_any(1)
    {
        dmg = x(dmg).fmul_m(HALF.get()).to_f32();
    }
    if !damager.is_null()
        && (damager == GPtr::<u8>::from(this.towing_vehicle().read()) || damager == GPtr::<u8>::from(this.vehicle_being_towed().read()))
    {
        return;
    }
    if !le(x(dmg), x(threshold)) && this.info().status().get() != 5 {
        damage_effects(
            this.into(), &mut dmg, comp, damager, coors, dir, weapon, threshold, factor,
        );
    }
    // 0x6A83DF
    let dm = this.ptr().byte_add(0x5A0);
    if !ge(ld(this.into(), 0x4C0), c(0x437A_0000)) {
        if get_engine_status(dm.into()) >= 0xE1 {
            return;
        }
        set_engine_status(dm.into(), 0xE1);
        let e = GPtr::<u8>::from(this.damage_entity().read());
        this.burn_timer().write(0.0);
        this.explosion_victim().set(e.into());
        if !e.is_null() {
            register_reference(e.into(), this.ptr().byte_add(0x928));
        }
        let p = pick_random_passenger(this.into());
        if !p.is_null() {
            ped_say(p, 0x21, 0x5DC, f32::from_bits(0x3F80_0000), 0, 0, 0);
        }
    } else if this.model_index().read() == 0x1A8 {
        if !ge(ld(this.into(), 0x4C0), c(0x43C8_0000)) {
            set_engine_status(dm.into(), 0xC8);
        } else if !ge(ld(this.into(), 0x4C0), c(0x4416_0000)) {
            set_engine_status(dm.into(), 0x64);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn damage_effects(
    this: GPtr<u8>,
    dmg: &mut f32,
    comp: u32,
    damager: GPtr<u8>,
    coors: GPtr<u8>,
    dir: GPtr<u8>,
    weapon: u32,
    threshold: f32,
    factor: f32,
) {
    let automobile = Automobile::from(this);
    let zero = X87::zero();
    if automobile.vehicle_flags().byte_intersects(VehicleFlags::IS_LAW_ENFORCER)
        && !find_player_vehicle(-1, 0).is_null()
        && damager == find_player_vehicle(-1, 0)
        && automobile.info().status().get() != 4
    {
        let pv = find_player_vehicle(-1, 0);
        let mine = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44)))).to_f32();
        if !X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(pv.byte_add(0x44))))
            .fcom(x(mine))
            .test_any(1)
        {
            let pv = find_player_vehicle(-1, 0);
            if !le(
                X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(pv.byte_add(0x44)))),
                c(0x3DCC_CCCD),
            ) {
                let ped = find_player_ped(-1);
                set_wanted_level_no_drop(ped, 1);
            }
        }
    }
    if automobile.info().status().get() == 0 && !le(x(*dmg), c(0x4248_0000)) {
        let mut f = x(*dmg).fdiv_m(automobile.mass().read()).fmul_m(EIGHT_HUNDRED.get()).fadd_m(HUNDRED.get());
        if !ge(c(0x437A_0000), f) {
            f = c(0x437A_0000);
        }
        let freq = ftol32(f) as u8;
        let time = 40000 / i32::from(freq);
        start_shake(get_pad(0), time as u32, u32::from(freq), 2000);
    }
    if !damager.is_null() && etype(damager) == 2 {
        automobile.last_weapon_damage_type().write(0x31);
        automobile.last_damage_entity().set_raw(damager);
        register_reference(damager.into(), this.byte_add(0x50C));
    }
    let dm = this.byte_add(0x5A0);
    // L3c..L30: the light statuses before the damage
    let mut lights = [0u32; 4];
    for (i, l) in lights.iter_mut().enumerate() {
        *l = get_light_status(dm, i as u32);
    }
    if automobile.info().status().get() == 0 {
        let idx = usize::from(PLAYER_IN_FOCUS.get());
        g::<u32>(0xB7_CE68 + idx * 0x190).write(TIME_MS.get());
    }
    // Ac: |moveSpeed|^2 as stored
    let (mx, my, mz) = (ld(this, 0x44), ld(this, 0x48), ld(this, 0x4C));
    let ms2 = mx.fmul(mx).fadd(my.fmul(my)).fadd(mz.fmul(mz)).to_f32();
    if !le(x(ms2), c(0x39D1_B717)) {
        let i = x(factor).fmul_m(*dmg).to_f32();
        dmg_draw_car_colliding_particles(this, coors, i, weapon);
    }
    let m = GPtr::<u8>::from(automobile.matrix().read());
    if !le(ld(m, 0x28), zero) || !le(x(ms2), c(0x3E99_999A)) {
        component_damage(this, *dmg, comp, coors, dir, weapon);
    }

    // 0x6A8044
    let h = automobile.handling_data().get();
    let mut d = x(*dmg)
        .fsub_m(threshold)
        .fmul_m(h.collision_damage_multiplier().read())
        .fmul_m(THREE_FIFTHS.get())
        .fmul_m(factor)
        .to_f32();
    let model = automobile.model_index().read();
    if model == 0x1AC {
        let e = GPtr::<u8>::from(automobile.damage_entity().read());
        if !e.is_null() && Entity::from(e).info().status().get() == 0 {
            d = x(d).fmul_m(SEVEN.get()).to_f32();
        }
    }
    if model == 0x1D1 || model == 0x1F5 || model == 0x234 {
        d = x(d).fmul_m(THIRTY.get()).to_f32();
    }
    let culprit = GPtr::<u8>::from(automobile.damage_entity().read());
    if !culprit.is_null() && Entity::from(culprit).model_index().read() == 0x1B0 {
        d = x(d).fmul_m(FIFTEEN.get()).to_f32();
    }
    *dmg = d;
    if !le(x(d), zero) {
        health_damage(this.into(), d, culprit);
    }
    for (i, &l) in lights.iter().enumerate() {
        if l != 1 && get_light_status(dm, i as u32) == 1 {
            add_audio_event(this.byte_add(0x138), 0x5C, 0.0);
            break;
        }
    }
}

fn health_damage(this: Automobile, d: f32, culprit: GPtr<u8>) {
    let five = c(0x40A0_0000);
    if !culprit.is_null()
        && etype(culprit) == 2
        && !rd::<GPtr<u8>>(culprit, 0x460).is_null()
        && !this.driver().get().ptr().is_null()
        && !le(x(d), five)
    {
        let mut diff = [0f32; 3];
        let dp = GPtr::from_raw(diff.as_mut_ptr()).cast::<u8>();
        vector_difference(dp, culprit.byte_add(0x44), this.ptr().byte_add(0x44));
        let v = x(diff[1])
            .fmul_m(this.last_collision_impact_velocity().y().read())
            .fadd(x(diff[2]).fmul_m(this.last_collision_impact_velocity().z().read()))
            .fadd(x(diff[0]).fmul_m(this.last_collision_impact_velocity().x().read()));
        let (veh, other) = if ge(v, X87::zero()) {
            (culprit, this.into())
        } else {
            (this.into(), culprit)
        };
        // L2c: the event (the frame reserves 0x28 bytes up to the SEH state)
        let mut ev = [0u32; 10];
        let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
        event_vehicle_damage_collision_ctor(evp, veh, other, 0x31);
        let driver = rd::<GPtr<u8>>(veh, 0x460);
        event_group_add(rd::<GPtr<u8>>(driver, 0x47C).byte_add(0x68), evp, 0);
        react_to_vehicle_damage(this.into(), rd::<GPtr<u8>>(veh, 0x460));
        wr::<u32>(evp, 0, 0x87_10D0);
        event_vehicle_damage_dtor(evp);
    }
    if !le(x(d), five) {
        let e = this.damage_entity().get().ptr();
        if !this.driver().get().ptr().is_null()
            && !e.is_null()
            && etype(e) == 2
            && !(find_player_vehicle(-1, 0) == this.ptr() && rd::<u8>(e, 0x4A4) == 2)
            && !rd::<GPtr<u8>>(e, 0x460).is_null()
        {
            let t = get_vehicle_type_for_audio(this.ptr().byte_add(0x138)) as u16 as i16;
            let ctx = match t {
                0 => 0x43,
                1 => 0x42,
                _ => 0x44,
            };
            ped_say(this.driver().get().ptr(), ctx, 0, f32::from_bits(0x3F28_F5C3), 0, 0, 0);
        }
        if find_player_vehicle(-1, 0) == this.ptr() && !e.is_null() {
            let p = pick_random_passenger(this.into());
            if !p.is_null() {
                let ctx = if etype(e) == 3 { 0x24 } else { 0x1D };
                ped_say(p, ctx, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            }
        }
        interesting_events_add(GPtr::from_addr(0xC0_B058), 0x11, this.into());
    }
    // ebx: the health before, as an integer
    let before = ftol32(ld(this.into(), 0x4C0));
    let mission = this.vehicle_flags().byte_intersects(VehicleFlags::TAKE_LESS_DAMAGE);
    let loss = if find_player_vehicle(-1, 0) == this.ptr() {
        x(d).fmul_m(if mission { f32::from_bits(0x3E2A_AAAB) } else { 0.5 })
    } else if mission {
        x(d).fmul_m(ONE_TWELFTH.get())
    } else {
        let e = this.damage_entity().get().ptr();
        if !e.is_null() && e == find_player_vehicle(-1, 0) {
            x(d).fmul_m(TWO_THIRDS.get())
        } else {
            x(d).fmul_m(QUARTER.get())
        }
    };
    this.health().write(loss.fsubr_m(this.health().read()).to_f32());
    if g::<u8>(0x96_9164).read() != 0 {
        let e = this.damage_entity().get().ptr();
        if !e.is_null() && e == find_player_vehicle(-1, 0) {
            v_blow_up_car(this.into(), this.damage_entity().get().ptr(), 0);
            return;
        }
    }
    if !ld(this.into(), 0x4C0).fcom(X87::zero()).test_parity(0x41) && (before as i16) > 0 {
        let e = this.damage_entity().get();
        this.health().write(f32::from_bits(0x3F80_0000));
        if !e.is_null() && e.model_index().read() == 0x1B0 && find_player_vehicle(-1, 0) != this.ptr() {
            v_blow_up_car(this.into(), this.damage_entity().get().ptr(), 0);
        }
    }
}

fn component_damage(this: GPtr<u8>, dmg: f32, comp: u32, coors: GPtr<u8>, dir: GPtr<u8>, weapon: u32) {
    let automobile = Automobile::from(this);
    let dm = this.byte_add(0x5A0);
    let mass = || automobile.mass().read();
    let apply = |part: i32| {
        let h = GPtr::<u8>::from(automobile.handling_data().read());
        let mult = rd::<f32>(h, 0xC8);
        apply_damage(dm, this, (part as u32) as i32, x(dmg).fmul_m(FOUR.get()).to_f32(), mult);
    };
    // `g * mass < dmg` (the `fld g; fmul mass; fcomp dmg; test ah, 5; jnp` tests)
    let heavy = |g_addr: usize| !ge(gf(g_addr).fmul_m(mass()), x(dmg));
    let c_m = |v: X87, bits: u32| v.fcom(c(bits));
    match (comp & 0xFFFF).wrapping_sub(1) {
        0 => apply(5),
        1 => apply(6),
        4 => apply(7),
        5 => apply(8),
        6 => apply(9),
        7 => apply(0xA),
        8 => apply(0xB),
        9 => apply(0xC),
        18 => apply(0xF),
        2 => {
            apply(0x10);
            let m = GPtr::<u8>::from(automobile.matrix().read());
            // A14: dir . right, A10: (coors - pos) . right / bbox max x
            let side_dir = X87::from_f64_exact(dot_product(dir, m).to_f64()).to_f32();
            let pos = if m.is_null() {
                this.byte_add(4)
            } else {
                m.byte_add(0x30)
            };
            let mut out = [0f32; 3];
            let r = vector_sub(GPtr::from_raw(out.as_mut_ptr()).cast(), coors, pos);
            let off = X87::from_f64_exact(dot_product(r, m).to_f64()).to_f32();
            let off = x(off).fdiv_m(rd::<f32>(get_col_model(this), 0xC)).to_f32();
            let mut bits = 0u32;
            let o = x(off);
            if !c_m(o, 0x3F33_3333).test_any(0x41)
                || (!le(o, c(0x3F00_0000)) && !ge(x(side_dir), c(0xBF00_0000)) && heavy(0x8D_3158))
            {
                bits = 8;
            } else if !c_m(o, 0xBF33_3333).test_parity(0x05)
                || (!ge(o, c(0xBF00_0000)) && !le(x(side_dir), c(0x3F00_0000)) && heavy(0x8D_3158))
            {
                bits = 4;
            }
            if get_panel_status(dm, 5) >= 1
                && (heavy(0x8D_3150) || ((weapon as i32) < 0x2F && rand_at(0x6A_7D76) & 3 == 0))
            {
                bits |= 1;
            }
            if get_panel_status(dm, 5) >= 2 && heavy(0x8D_3154) {
                bits |= 2;
            }
            if bits & 1 != 0 {
                apply(5);
            }
            if bits & 4 != 0 {
                apply(0xB);
            }
            if bits & 8 != 0 {
                apply(0xC);
            }
            if bits & 2 != 0 {
                apply(0xF);
            }
        }
        3 => {
            apply(0x11);
            let m = GPtr::<u8>::from(automobile.matrix().read());
            let pos = if m.is_null() {
                this.byte_add(4)
            } else {
                m.byte_add(0x30)
            };
            let mut out = [0f32; 3];
            let r = vector_sub(GPtr::from_raw(out.as_mut_ptr()).cast(), coors, pos);
            let a10 = X87::from_f64_exact(dot_product(r, m).to_f64()).to_f32();
            let v = x(a10).fdiv_m(rd::<f32>(get_col_model(this), 0xC));
            let van = automobile.vehicle_flags().byte_intersects(VehicleFlags::IS_VAN);
            let mut bits = 0u32;
            if van && !le(v, c(0x3DCC_CCCD)) && heavy(0x8D_3158) {
                bits = 0x40;
            } else if van && !ge(v, c(0xBDCC_CCCD)) && heavy(0x8D_3158) {
                bits = 0x20;
            }
            if get_panel_status(dm, 6) < 2 {
                bits |= 0x10;
            }
            if bits & 0x10 != 0 {
                apply(6);
            }
            if bits & 0x20 != 0 {
                apply(9);
            }
            if bits & 0x40 != 0 {
                apply(0xA);
            }
        }
        _ => {}
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_VEHICLE_DAMAGE];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
