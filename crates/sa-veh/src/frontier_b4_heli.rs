//! `CHeli::ProcessControl` and what it reaches. Ported from the
//! 1.0 US bytes (gta-reversed only calls the original); unverified (docs/verify/HOWTO.md).

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::views::PhysicalFlags;
use crate::rdata::{SIX_AND_TWO_THIRDS, ELEVEN_OVER_20000};
use sa_core::rdata::{FORTY, MINUS_THIRTY, ONE, HUNDRED, ONE_OVER_32767, TEN, THREE, ONE_THOUSANDTH, ONE_HUNDREDTH, ONE_FIFTIETH, ONE_TWENTIETH, ONE_TENTH};
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::Heli;
use sa_world::views::Vehicle;
use sa_core::abi::{HookReg, NativeReg};
use sa_core::field::v3_ptr as vp;
use sa_core::mem::GPtr;
use sa_core::{hook, native, orig};
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt};
use sa_math::x87::X87;

use crate::bindings::{automobile_process_control, weapon_fire_one_instant_hit_round};
use crate::common::{f32_of, g, rand_at, rd, wr, x, xi};
use crate::air2::process_weapons as vehicle_process_weapons;
use crate::mvpd_v6::horn_just_down;
use sa_core::bindings::{
    general_random_int_in_range, matrix_mul_vec, random_float_in_range, task_new, vector_magnitude, vector_normalise,
    world_get_is_line_of_sight_clear,
};
use sa_pop::bindings::add_ped;
use sa_input::bindings::get_pad;
use sa_pop::carctrl3::{time_ms as now, time_step};
use sa_world::bindings::{cull_zones_no_police, find_player_entity, fx_kill, get_at_direction, interesting_events_add, multiply3x3, placeable_get_top_direction, player_no_rain, report_weapon_event, ropes_register_rope, anim_blend_animation, find_ground_z_for_3d_coord, get_water_level_no_waves, matrix_copy_ctor, matrix_dtor, sequence_add_task, sequence_ctor, task_wander_cop_ctor, tm_set_task, vector_add_assign};
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_stream::bindings::find_player_wanted;
use sa_world::world::common::entity_pos;

use sa_pop::bindings::audio_say_pedless as say_pedless;
use sa_core::timer::PREV_TIME_MS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_core::mvpb_app::INTERESTING_EVENTS_FLAGS;
orig! {
    fn send_down_swat(h: GPtr<u8>) -> u8 = thiscall 0x6C69C0 => crate::views::Heli::send_down_swat_port;
    fn task_use_swat_rope_ctor(t: GPtr<u8>, rope: GPtr<u8>, heli: GPtr<u8>) -> GPtr<u8> = thiscall 0x659470 => unported;
    fn heli_find_swat_position(h: GPtr<u8>, out: GPtr<u8>, i: u32) -> GPtr<f32> = thiscall 0x6C4760 => crate::frontier_b4_heli::heli_find_swat_position_native;
    fn ropes_set_speed_of_top_node(id: GPtr<u8>, sx: f32, sy: f32, sz: f32) = cdecl 0x555DF0 => unported;
    fn do_blade_collision(v: GPtr<u8>, px: f32, py: f32, pz: f32, m: GPtr<u8>, rotor: u32, radius: f32, mult: u32) -> u8 = thiscall 0x6E2E50 => crate::vehicle_blade_collision::vehicle_do_blade_collision;
    fn wind_register_one(px: f32, py: f32, pz: f32, ty: i32, power: f32) = cdecl 0x72C8B0 => unported;
    fn vehicle_update_winch(v: GPtr<u8>) = thiscall 0x6D3B80 => crate::vehicle2::update_winch;
}

/// The rope position `i` of the four (x -1.2 / 1.2, y -1 / 1, z -0.5, in the bytes' order 0..3:
/// (-x, -y), (x, -y), (-x, y), (x, y)); `i` above 3 (unsigned) gives the zero vector. Phase B
/// native only: callers keep EDX across the call. The stores are the bytes' immediate bit patterns.
#[native(addr = 0x6C4760, conv = thiscall, name = "CHeli::FindSwatPositionRelativeToHeli")]
pub fn heli_find_swat_position_native(_h: GPtr<u8>, out: GPtr<u8>, i: u32) -> GPtr<f32> {
    const NEG_X: u32 = 0xBF99_999A; // -1.2
    const POS_X: u32 = 0x3F99_999A; // 1.2
    const NEG_Y: u32 = 0xBF80_0000; // -1.0
    const POS_Y: u32 = 0x3F80_0000; // 1.0
    const Z: u32 = 0xBF00_0000; // -0.5
    let v = match i {
        0 => [NEG_X, NEG_Y, Z],
        1 => [POS_X, NEG_Y, Z],
        2 => [NEG_X, POS_Y, Z],
        3 => [POS_X, POS_Y, Z],
        _ => [0, 0, 0],
    };
    wr::<u32>(out, 0, v[0]);
    wr::<u32>(out, 4, v[1]);
    wr::<u32>(out, 8, v[2]);
    out.cast()
}

#[hook]
impl Heli {
    /// Otherwise the target: mission 0x28 (police heli) the player entity unless the player sits in
    /// a heli / plane (then it may shoot: `shoot`); mission 0x27 the autopilot's target car +0x41C
    /// when handling flag +0x988 bit 1; a player-driven police maverick (497) with the light on: no
    /// target (a point 30 ahead and 10 below).
    #[hook(addr = 0x6C7050, conv = thiscall, name = "CHeli::ProcessControl", this = "CHeli", expect = "83 EC 54 53 55 56 57 8B F1",
           unverified = "frontier2-b12-r", route = "L2", hazards = "heap-writes,x87-transcendental",
           note = "rand at_site 0x6C748E / 0x6C764D / 0x6C7672 / 0x6C7952; FSQRT of the light distance; reads an unwritten local only on a path that never uses it; fires a round, registers ropes")]
    pub fn process_control(self) {
        automobile_process_control(self.into());
        if !self.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON) && !self.dust_particle().read().is_null() {
            fx_kill(self.dust_particle().read());
            self.dust_particle().write(GPtr::NULL);
            self.heli_dust_fx_time_const().write(0.0);
        }
        let driver: Ped = self.driver().get();
        let pad = i32::from(!driver.is_null() && (driver.ped_type().read() as u32) == 1);
        if horn_just_down(get_pad(pad)) != 0 {
            self.search_light_enabled().write_raw(u8::from(self.search_light_enabled().read_raw() == 0));
        }
        // `shoot` = [esp+0x13], `light` = bl, `target` = ebp / [esp+0x14]
        let mut shoot = false;
        'light: {
            if self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) || player_no_rain() != 0 {
                self.search_light_intensity().write(0.0);
                break 'light;
            }
            let mission = self.auto_pilot().car_mission().read();
            let mut light = false;
            let mut target = GPtr::<u8>::NULL;
            let player_in_air = || {
                !find_player_vehicle(-1, 0).is_null()
                    && (rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 3 || rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 4)
            };
            if mission == 0x28 && !player_in_air() {
                light = true;
                shoot = true;
                target = find_player_entity(-1);
            } else if mission == 0x27 && !GPtr::<u8>::from(self.auto_pilot().target_entity().read()).is_null() && self.heli_flags().read() & 2 != 0 {
                target = GPtr::<u8>::from(self.auto_pilot().target_entity().read());
                light = true;
            } else if self.info().status().get() == 0 && self.model_index().read() == 0x1F1 && self.search_light_enabled().read_raw() != 0 {
                light = true;
            }
            if self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                light = false;
                shoot = false;
            }
            self.search_light_enabled().write_raw(u8::from(light));
            if !light {
                break 'light;
            }
            // p = the target point [esp+0x1C], v = its speed [esp+0x40]
            let mut p = [0f32; 3];
            let speed_of;
            if !target.is_null() {
                let tp = entity_pos(target);
                p = [rd::<f32>(tp, 0), rd::<f32>(tp, 4), rd::<f32>(tp, 8)];
                speed_of = target;
            } else {
                let mut at = [0f32; 3];
                let a = get_at_direction(self.into(), GPtr::from_raw(at.as_mut_ptr())).cast::<u8>();
                let ax = f32_of(x(rd::<f32>(a, 0)).fmul_m(MINUS_THIRTY.get()));
                let ay = f32_of(x(rd::<f32>(a, 4)).fmul_m(MINUS_THIRTY.get()));
                let az = f32_of(x(rd::<f32>(a, 8)).fmul_m(MINUS_THIRTY.get()));
                let mut top = [0f32; 3];
                let t = placeable_get_top_direction(self.into(), GPtr::from_raw(top.as_mut_ptr())).cast::<u8>();
                let tx = x(rd::<f32>(t, 0)).fmul_m(TEN.get());
                let ty = f32_of(x(rd::<f32>(t, 4)).fmul_m(TEN.get()));
                let tz = f32_of(x(rd::<f32>(t, 8)).fmul_m(TEN.get()));
                let pos = entity_pos(self.into());
                let sx = tx.fadd_m(rd::<f32>(pos, 0));
                let sy = x(ty).fadd_m(rd::<f32>(pos, 4));
                let sz = f32_of(x(tz).fadd_m(rd::<f32>(pos, 8)));
                p[0] = f32_of(sx.fadd_m(ax));
                p[1] = f32_of(sy.fadd_m(ay));
                p[2] = f32_of(x(sz).fadd_m(az));
                speed_of = self.into();
            }
            let v = [rd::<f32>(speed_of, 0x44), rd::<f32>(speed_of, 0x48), rd::<f32>(speed_of, 0x4C)];
            let mut elapsed = now().wrapping_sub(self.search_light_timer().read()) as i32;
            if elapsed > 1000 {
                let vx = x(v[0]).fmul_m(HUNDRED.get());
                let vy = x(v[1]).fmul_m(HUNDRED.get());
                let n = (elapsed.wrapping_sub(1001) as u32) / 1000 + 1;
                elapsed = elapsed.wrapping_add((n as i32).wrapping_mul(-1000));
                for _ in 0..n {
                    for k in (1..6isize).rev() {
                        wr::<u32>(self.ptr(), 0x9C0 + 4 * k, rd::<u32>(self.ptr(), 0x9C0 + 4 * (k - 1)));
                        self.search_light_history_x().at(k as usize).bits().write(rd::<u32>(self.ptr(), 0x9D8 + 4 * (k - 1)));
                    }
                    self.search_light_timer().write(self.search_light_timer().read().wrapping_add(1000));
                    self.field_9_c0().x().write(f32_of(vx.fadd_m(p[0])));
                    self.search_light_history_x().at(0).write(f32_of(x(p[1]).fadd(vy)));
                }
            }
            let f = xi(elapsed).fmul_m(ONE_THOUSANDTH.get());
            self.search_light_target().z().write(p[2]);
            let one_f = x(ONE.get()).fsub(f);
            let sx = one_f.fmul_m(self.field_9_c0().z().read()).fadd(f.fmul_m(self.field_9_c0().y().read()));
            let sx_f = f32_of(sx);
            self.search_light_target().x().write(sx_f);
            let sy = one_f.fmul_m(self.search_light_history_x().at(2).read()).fadd(f.fmul_m(self.search_light_history_x().at(1).read()));
            self.search_light_target().y().write(f32_of(sy));
            let pos = entity_pos(self.into());
            let ddy = sy.fsub_m(rd::<f32>(pos, 4));
            let ddx = x(sx_f).fsub_m(rd::<f32>(pos, 0));
            let dist = ddy.fmul(ddy).fadd(ddx.fmul(ddx)).fsqrt();
            let dist_f = f32_of(dist);
            if !le_or_nan(dist, x(60.0)) {
                self.search_light_intensity().write(0.0);
            } else if !ge_or_nan(x(dist_f), x(40.0)) {
                self.search_light_intensity().write(1.0);
            } else {
                self.search_light_intensity().write(f32_of(x(dist_f).fsub_m(FORTY.get()).fmul_m(ONE_TWENTIETH.get()).fsubr_m(ONE.get())));
            }
            let dx = f32_of(x(p[0]).fsub_m(sx_f));
            let dy = x(p[1]).fsub(sy);
            let restart = if lt(x(self.search_light_intensity().read()), x(f32::from_bits(0x3F66_6666))) {
                true
            } else {
                gt(dy.fmul(dy).fadd(x(dx).fmul_m(dx)), x(49.0))
            };
            if restart {
                let t = now();
                self.shoot_timer().write(t);
                self.time_for_minigun_firing().write(t);
            } else {
                let t = now();
                if t > self.police_shout_timer().read() {
                    let r = rand_at(0x6C_748E);
                    self.police_shout_timer().write(((r & 0xFFF) as u32).wrapping_add(t).wrapping_add(0x1194));
                }
            }
            if !shoot {
                break 'light;
            }
            let wanted_level = || {
                let data = rd::<GPtr<u8>>(find_player_ped(-1), 0x480);
                let w = if data.is_null() { GPtr::<u8>::NULL } else { rd::<GPtr<u8>>(data, 0) };
                rd::<u32>(w, 0x2C)
            };
            let mut delay: i32 = match wanted_level() {
                0..=2 => 999_999,
                3 => 10_000,
                4 => 5000,
                5 => 3500,
                6 => 2000,
                _ => dx.to_bits() as i32,
            };
            if wanted_level() != 0 {
                say_pedless(GPtr::from_addr(0xB6_BC90), 0x34, 0xAE, self.into(), 0, 1.0, 0, 0, 0);
            }
            if cull_zones_no_police() != 0 {
                delay /= 2;
            }
            if target != find_player_ped(-1) {
                delay = 5000;
            }
            let delay = delay as u32;
            if rd::<u8>(find_player_wanted(-1), 0x1E) & 7 != 0 {
                let t = now();
                self.shoot_timer().write(t);
                self.time_for_minigun_firing().write(t);
                break 'light;
            }
            let mut off = [0.0, f32::from_bits(0x4060_0000), -1.0];
            let mut gun = [0f32; 3];
            matrix_mul_vec(vp(&mut gun), GPtr::<u8>::from(self.matrix().read()), vp(&mut off));
            let due = self.shoot_timer().read().wrapping_add(delay);
            if now() > due && PREV_TIME_MS.get() <= due && world_get_is_line_of_sight_clear(vp(&mut gun), vp(&mut p), 1, 0, 0, 0, 0, 0, 0) == 0 {
                let t = now();
                self.shoot_timer().write(t);
                self.time_for_minigun_firing().write(t);
            }
            let t = now();
            if t <= self.shoot_timer().read().wrapping_add(delay) || t <= self.time_for_minigun_firing().read() {
                break 'light;
            }
            let mut tgt = p;
            let r = (rand_at(0x6C_764D) & 0xFF) - 0x80;
            tgt[0] = f32_of(xi(r).fmul_m(ONE_FIFTIETH.get()).fadd_m(tgt[0]));
            let r = (rand_at(0x6C_7672) & 0xFF) - 0x80;
            tgt[1] = f32_of(xi(r).fmul_m(ONE_FIFTIETH.get()).fadd_m(tgt[1]));
            let mut dir = [
                f32_of(x(p[0]).fsub_m(gun[0])),
                f32_of(x(p[1]).fsub_m(gun[1])),
                f32_of(x(p[2]).fsub_m(gun[2])),
            ];
            vector_normalise(GPtr::from_raw(&mut dir as *mut [f32; 3]));
            let a = x(dir[0]).fmul_m(THREE.get());
            let a_f = f32_of(a);
            let b = x(dir[1]).fmul_m(THREE.get());
            let c = x(dir[2]).fmul_m(THREE.get());
            let c_f = f32_of(c);
            tgt[0] = f32_of(x(a_f).fadd_m(tgt[0]));
            tgt[1] = f32_of(b.fadd_m(tgt[1]));
            tgt[2] = f32_of(x(tgt[2]).fadd(c));
            let mut start = [
                f32_of(x(a_f).fadd_m(gun[0])),
                f32_of(x(gun[1]).fadd(b)),
                f32_of(x(gun[2]).fadd_m(c_f)),
            ];
            weapon_fire_one_instant_hit_round(GPtr::from_raw(start.as_mut_ptr()).cast(), GPtr::from_raw(tgt.as_mut_ptr()).cast(), 0x14);
            report_weapon_event(GPtr::from_addr(0xB6_BC90), 0x91, 0x1F, self.ptr().addr() as u32);
            let roll: X87 = random_float_in_range(0.0, 1.0);
            let next = if ge_or_nan(roll, x(g::<f32>(0x8D_33A4).read())) { 0x96 } else { 0x190 };
            self.time_for_minigun_firing().write(now().wrapping_add(next));
        }
        if self.auto_pilot().car_mission().read() == 0x28 && (self.num_swat_occupants().read() as u8) != 0 {
            send_down_swat(self.into());
            interesting_events_add(GPtr::from_addr(0xC0_B058), 0x1A, self.into());
        }
        for i in 0..4u32 {
            let timer = self.ptr().byte_add(0x9BA + i as isize);
            let tv = timer.read();
            if tv == 0 {
                continue;
            }
            timer.write(tv - 1);
            let mut rel = [0f32; 3];
            let s = heli_find_swat_position(self.into(), vp(&mut rel), i).cast::<u8>();
            let mut pos = [0f32; 3];
            matrix_mul_vec(vp(&mut pos), GPtr::<u8>::from(self.matrix().read()), s);
            let id = self.ptr().byte_add(i as isize);
            ropes_register_rope(id, 8, pos[0], pos[1], pos[2], 0, 0, 0, GPtr::NULL, 20_000);
            if timer.read() == 0 {
                let mut rel = [0f32; 3];
                let s = heli_find_swat_position(self.into(), vp(&mut rel), i).cast::<u8>();
                let mut v = [
                    f32_of(x(rd::<f32>(s, 0)).fmul_m(ONE_TWENTIETH.get())),
                    f32_of(x(rd::<f32>(s, 4)).fmul_m(ONE_TWENTIETH.get())),
                    f32_of(x(rd::<f32>(s, 8)).fmul_m(ONE_TWENTIETH.get())),
                ];
                let mut out = [0f32; 3];
                multiply3x3(vp(&mut out), GPtr::<u8>::from(self.matrix().read()), vp(&mut v));
                ropes_set_speed_of_top_node(id, out[0], out[1], 0.0);
            }
        }
        vehicle_update_winch(self.into());
        vehicle_process_weapons(self.into());
        if INTERESTING_EVENTS_FLAGS.get() & 1 != 0 {
            let mut chance = f32_of(x(time_step()).fmul_m(ONE_FIFTIETH.get()).fmul_m(ONE_TENTH.get()));
            if shoot {
                chance = f32_of(x(chance).fadd(x(chance)));
            }
            let r = rand_at(0x6C_7952);
            if !ge_or_nan(xi(r).fmul_m(ONE_OVER_32767.get()), x(chance)) {
                interesting_events_add(GPtr::from_addr(0xC0_B058), 0x15, self.into());
            }
        }
    }

    /// The rope's top point is the swat position (index count - 1) through a copy of the heli's
    /// matrix (`Multiply3x3`) plus the heli position; it needs ground within 2.5 of the target's z
    /// and no water at or above that ground.
    #[hook(addr = 0x6C69C0, conv = thiscall, name = "CHeli::SendDownSwat", this = "CHeli", expect = "6A FF 64 A1 00 00 00 00 68 F2 84 84 00",
           route = "L2", hazards = "heap-writes,x87-transcendental",
           note = "rand at_site 0x6C6A36; FSQRT distance; Magnitude / FindGroundZFor3DCoord ST0 read as f64; creates a ped, tasks and a rope")]
    pub fn send_down_swat(self) -> u8 {
        let tp = entity_pos(GPtr::<u8>::from(self.auto_pilot().target_entity().read()));
        let t = [rd::<f32>(tp, 0), rd::<f32>(tp, 4), rd::<f32>(tp, 8)];
        if (self.num_swat_occupants().read() as u8) == 0 || self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) || g::<u8>(0x8E_6314).read() != 1 {
            return 0;
        }
        if rand_at(0x6C_6A36) & 0x7F != 0 {
            return 0;
        }
        let m: MatrixLink = self.matrix().get();
        let pos = entity_pos(self.into());
        let dz = x(rd::<f32>(pos, 8)).fsub_m(t[2]);
        let dy = x(rd::<f32>(pos, 4)).fsub_m(t[1]);
        let dx = x(rd::<f32>(pos, 0)).fsub_m(t[0]);
        let d = dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz)).fsqrt();
        if gt(d, x(50.0)) {
            return 0;
        }
        let mag = X87::from_f64_exact(vector_magnitude(self.ptr().byte_add(0x44).cast()));
        if gt(mag, x(0.1)) {
            return 0;
        }
        let mut local = [0u32; 18];
        let lm: GPtr<u8> = GPtr::from_raw(local.as_mut_ptr()).cast();
        matrix_copy_ctor(lm, m.into());
        let count = self.num_swat_occupants().read() as u8;
        let mut rel = [0f32; 3];
        let s = heli_find_swat_position(self.into(), vp(&mut rel), u32::from(count) - 1);
        let mut r = [0f32; 3];
        multiply3x3(vp(&mut r), lm, s.cast());
        vector_add_assign(vp(&mut r), entity_pos(self.into()));
        let gz = f32_of(X87::from_f64_exact(find_ground_z_for_3d_coord(r[0], r[1], r[2], GPtr::NULL, GPtr::NULL)));
        let mut dzg = x(t[2]).fsub_m(gz);
        if !ge_or_nan(dzg, x(0.0)) {
            dzg = dzg.fchs();
        }
        let mut water = [0f32; 1];
        let ok = !ge_or_nan(dzg, x(2.5))
            && (get_water_level_no_waves(r[0].to_bits(), r[1].to_bits(), r[2].to_bits(), GPtr::from_raw(water.as_mut_ptr()), GPtr::NULL, GPtr::NULL) == 0
                || !ge_or_nan(x(water[0]), x(gz)));
        if !ok {
            matrix_dtor(lm);
            return 0;
        }
        let rope = self.ptr().byte_add(isize::from(count) - 1);
        ropes_register_rope(rope, 8, r[0], r[1], r[2], 0, 0, 0, GPtr::NULL, 20_000);
        let ped = add_ped(6, 3, GPtr::from_raw(r.as_mut_ptr()), 1);
        let seq = task_new(0x40);
        let seq = if seq.is_null() { seq } else { sequence_ctor(seq) };
        let t1 = task_new(0x1C);
        let t1 = if t1.is_null() { t1 } else { task_use_swat_rope_ctor(t1, self.ptr().byte_add(isize::from(self.num_swat_occupants().read() as u8) - 1), self.into()) };
        sequence_add_task(seq, t1);
        let t2 = task_new(0x50);
        let t2 = if t2.is_null() {
            t2
        } else {
            let dir = general_random_int_in_range(0, 8);
            task_wander_cop_ctor(t2, 4, dir as u32)
        };
        sequence_add_task(seq, t2);
        tm_set_task(rd::<GPtr<u8>>(ped, 0x47C).byte_add(4), seq, 3, 0);
        wr::<u32>(ped, 0x1C, rd::<u32>(ped, 0x1C) & 0xFFFF_FFFE);
        let left = (self.num_swat_occupants().read() as u8).wrapping_sub(1);
        self.num_swat_occupants().write((left) as i8);
        wr::<u8>(self.ptr(), 0x9BA + isize::from(left), 0xAA);
        anim_blend_animation(rd::<GPtr<u8>>(ped, 0x18), 0, 0x98, 4.0);
        matrix_dtor(lm);
        1
    }

    /// Above 0.015 with a rotor frame (+0x678): the rotor atomic's bounding sphere (radius > 0.1)
    /// cuts with `DoBladeCollision` (rotor type -3, damage by model: 0.9 / 0.8 / 0.5 / 1.0) for
    /// status 0 / 8, and the wind modifier registers (power `min(rotor * 6.67, 1)` for status 0 / 3
    /// above 0.0075, 1.0 for status 2).
    #[hook(addr = 0x6C4E60, conv = thiscall, name = "CHeli::ProcessFlyingCarStuff", this = "CHeli", expect = "64 A1 00 00 00 00 6A FF 68 6E 84 84 00",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "FSQRT of the camera distance; the stack CMatrix copies live on the Rust stack; the SEH frame is not reproduced")]
    pub fn process_flying_car_stuff(self) {
        use crate::mvpb_a1::flying_control;
        use sa_core::bindings::{frame_for_all_objects, matrix_attach, rp_atomic_resync_interpolated_sphere};
        use sa_world::bindings::audio_add_event;
        let status = self.info().status().get();
        let ts = time_step();
        if status != 0 && status != 8 && status != 3 {
            if !HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::IS_HELI) {
                return;
            }
            self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
            let d = x(ts).fmul_m(ELEVEN_OVER_20000.get());
            if ge_or_nan(d, x(self.wheel_speed().at(1).read())) {
                self.wheel_speed().at(1).write(0.0);
            } else {
                self.fake_physics().write(0);
                self.wheel_speed().at(1).write(f32_of(x(self.wheel_speed().at(1).read()).fsub(d)));
            }
        } else {
            let model = self.model_index().read();
            if !ge_or_nan(x(self.wheel_speed().at(1).read()), x(f32::from_bits(0x3E61_47AE))) && !self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                let inc = if model == 0x1D1 || model == 0x1F5 { f32::from_bits(0x3B44_9BA6) } else { f32::from_bits(0x3A83_126F) };
                self.wheel_speed().at(1).write(f32_of(x(self.wheel_speed().at(1).read()).fadd_m(inc)));
            }
            if !le_or_nan(x(self.wheel_speed().at(1).read()), x(f32::from_bits(0x3E19_999A))) {
                let parked = self.physical_flags().read().contains(PhysicalFlags::TOUCHING_WATER) && (model == 0x1BF || model == 0x1A1);
                let ctl = |o: isize| rd::<f32>(self.ptr(), o);
                if self.vehicle_flags2().byte_intersects(VehicleFlags2::IS_RC_VEHICLE) {
                    flying_control(self.into(), 2, ctl(0x98C), ctl(0x990), ctl(0x994), ctl(0x998));
                } else {
                    let k = f32::from_bits(0x3CA3_D70A);
                    let still = |o: isize| le_or_nan(x(rd::<f32>(self.ptr(), o)).fabs(), x(k));
                    let skip = (self.num_contact_wheels().read() >= 4 || parked)
                        && le_or_nan(x(ctl(0x998)), X87::from_f64_exact(0.0))
                        && still(0x44)
                        && still(0x48)
                        && still(0x4C);
                    if !skip {
                        flying_control(self.into(), 6, ctl(0x98C), ctl(0x990), ctl(0x994), ctl(0x998));
                    }
                }
            }
            let frame: GPtr<u8> = self.car_nodes().at(12).read().into();
            if !le_or_nan(x(self.wheel_speed().at(1).read()), x(f32::from_bits(0x3C75_C290))) && !frame.is_null() {
                let mut a = [0u32; 0x12];
                let am: GPtr<u8> = GPtr::from_raw(a.as_mut_ptr()).cast();
                matrix_attach(am, frame.byte_add(0x10), 0);
                let mut atomic = [0u32; 1];
                frame_for_all_objects(self.car_nodes().at(12).read().into(), 0x6A_0750, GPtr::from_raw(atomic.as_mut_ptr()).addr() as u32);
                if atomic[0] != 0 {
                    let at = GPtr::<u8>::from_addr(atomic[0] as usize);
                    if rd::<u8>(at, 0x4C) & 2 != 0 {
                        rp_atomic_resync_interpolated_sphere(at);
                    }
                    let radius = rd::<f32>(at, 0x28);
                    if !le_or_nan(x(radius), x(f32::from_bits(0x3DCC_CCCD))) {
                        let scale = match model {
                            0x1D1 | 0x1F5 => f32::from_bits(0x3F66_6666),
                            0x1D5 | 0x1BF => f32::from_bits(0x3F4C_CCCD),
                            0x1A9 => 0.5,
                            _ => 1.0,
                        };
                        let st = self.info().status().get();
                        if st == 0 || st == 8 {
                            let pos = [a[0xC], a[0xD], a[0xE]].map(f32::from_bits);
                            do_blade_collision(self.into(), pos[0], pos[1], pos[2], GPtr::<u8>::from(self.matrix().read()), 0xFFFF_FFFD, radius, scale.to_bits());
                        }
                    }
                }
                let st = self.info().status().get();
                let pos = entity_pos(self.into());
                let p3 = [rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8)];
                if st == 0 || st == 3 {
                    if !le_or_nan(x(self.wheel_speed().at(1).read()), x(f32::from_bits(0x3BF5_C290))) {
                        let v = x(self.wheel_speed().at(1).read()).fmul_m(SIX_AND_TWO_THIRDS.get());
                        let power = if ge_or_nan(x(ONE.get()), v) { f32_of(v) } else { 1.0 };
                        wind_register_one(p3[0], p3[1], p3[2], 1, power);
                    }
                } else if st == 2 {
                    wind_register_one(p3[0], p3[1], p3[2], 1, 1.0);
                }
                sa_world::bindings::matrix_dtor(am);
            }
        }
        let model = self.model_index().read();
        if model == 0x1D1 || model == 0x1F5 {
            return;
        }
        let rot = x(self.wheel_speed().at(1).read());
        if ge_or_nan(rot, x(f32::from_bits(0x3E1D_B22D))) || le_or_nan(rot, x(f32::from_bits(0x3B90_2DE0))) {
            return;
        }
        let frame: GPtr<u8> = self.car_nodes().at(12).read().into();
        if frame.is_null() {
            return;
        }
        let hp = entity_pos(self.into());
        let cp = entity_pos(GPtr::from_addr(0xB6_F028));
        let dz = f32_of(x(rd::<f32>(cp, 8)).fsub_m(rd::<f32>(hp, 8)));
        let dy = f32_of(x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(hp, 4)));
        let dxe = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(hp, 0));
        let dx = f32_of(dxe);
        let d2e = dxe.fmul_m(dx).fadd(x(dy).fmul_m(dy)).fadd(x(dz).fmul_m(dz));
        let d2 = f32_of(d2e);
        if ge_or_nan(d2e, x(400.0)) {
            return;
        }
        let diff = x(self.prop_rotate().read()).fsub_m(self.wheel_rotation().at(1).read()).fabs();
        if le_or_nan(diff, x(f32::from_bits(0x3F06_0A92))) {
            return;
        }
        let mut b = [0u32; 0x12];
        let bm: GPtr<u8> = GPtr::from_raw(b.as_mut_ptr()).cast();
        let mut c = [0u32; 0x12];
        let cm: GPtr<u8> = GPtr::from_raw(c.as_mut_ptr()).cast();
        matrix_attach(bm, frame.byte_add(0x10), 0);
        let mut v = [b[0], b[1], b[2]].map(f32::from_bits);
        let mut w = [0f32; 3];
        let r = multiply3x3(vp(&mut w), GPtr::<u8>::from(self.matrix().read()), vp(&mut v));
        let w = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
        let mut d = x(d2).fsqrt();
        let k = x(ONE_HUNDREDTH.get());
        if !le_or_nan(k, d) {
            d = k;
        }
        let inv = d.fdivr_m(ONE.get());
        let nx = x(dx).fmul(inv);
        let ny = inv.fmul_m(dy);
        let nz = inv.fmul_m(dz);
        let dot = x(w[2]).fmul(nz).fadd(x(w[1]).fmul(ny)).fadd(x(w[0]).fmul(nx));
        if !le_or_nan(dot.fabs(), x(f32::from_bits(0x3F73_3333))) {
            audio_add_event(self.ptr().byte_add(0x138), 0x5E, 0.0);
            self.prop_rotate().write(f32::from_bits(self.wheel_rotation().at(1).read().to_bits()));
        }
        sa_world::bindings::matrix_dtor(cm);
        sa_world::bindings::matrix_dtor(bm);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_HELI_PROCESS_CONTROL, HOOK_HELI_SEND_DOWN_SWAT, HOOK_HELI_PROCESS_FLYING_CAR_STUFF];

/// This module's phase B natives.
pub const NATIVES: &[NativeReg] = &[NATIVE_HELI_FIND_SWAT_POSITION_NATIVE];
