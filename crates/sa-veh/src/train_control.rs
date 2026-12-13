//! `CTrain::ProcessControl`, the rail driver of every train
//! carriage (and the free physics of a derailed one). Ported from the 1.0 US bytes; gta-reversed
//! as a structural guide only (the node walk, the station flags and the buoyancy force slot differ;
//! the bytes win).

use crate::rdata::ONE_OVER_125;
use sa_core::rdata::{HALF, MINUS_ONE, MINUS_THIRTY, ONE, ONE_EIGHTH, ONE_OVER_256, ONE_THIRD, THIRTY, TWO_HUNDRED_FIFTY_FIVE, TWO_PI, ONE_OVER_500, THREE_FIVE_HUNDREDTHS, ONE_FIFTIETH, ONE_TWENTIETH, NINETEEN_TWENTIETHS};
use sa_core::view::View;
use crate::views::Train;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::find_player_ped;

use crate::common::{g, rand_at, rd, wr, x, xi};

use crate::bindings::audio_service;
use crate::bindings::find_maximum_speed_to_stop_at_stations;
use sa_input::bindings::get_pad;
use sa_core::bindings::matrix_update_rw_matrix as matrix_update_rw;
use sa_pop::bindings::scan_for_ped_danger;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::audio_add_event as add_audio_event;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::pad_start_shake as start_shake;
use sa_world::bindings::physical_process_control;
use crate::bindings::area_check_stub;
use crate::bindings::get_lighting_from_collision;
use sa_world::bindings::entity_update_rw_frame as update_rw_frame;
use sa_world::bindings::vector_sub;
use sa_world::bindings::apply_move_speed;
use sa_world::bindings::buoyancy_process as process_buoyancy;
use sa_world::bindings::cam_shake;
use sa_world::bindings::col_lighting_get_current as get_current_lighting;
use crate::bindings::mark_surrounding_entities as mark_surrounding_entities_for_collision_with_train;
use sa_world::bindings::pad_get_accelerate as get_accelerate;
use sa_world::bindings::pad_get_brake as get_brake;
use sa_world::bindings::physical_remove_and_add as remove_and_add;
use sa_world::bindings::placeable_get_top_direction as get_top_direction;
use sa_world::bindings::simple_transform_update_rw_matrix;
use sa_world::bindings::skip_physics;
use sa_core::bindings::cross_product;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_pop::globals::MODEL_VIEWER;
orig! {
    fn find_num_carriages_pulled(t: GPtr<u8>) -> u32 = thiscall 0x6F5CD0 => crate::views::Train::find_num_carriages_pulled_port;
    fn calc_distance_to_forbidden_train_crossing(px: f32, py: f32, pz: f32, mx: f32, my: f32, mz: f32, ignore: u8, out: GPtr<u8>) -> f64 = cdecl 0x4418E0 => calc_distance_native;
    fn train_node_get_posn(n: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall 0x6F5440 => node_posn_native;
    fn is_in_tunnel(t: GPtr<u8>) -> u8 = thiscall 0x6F6320 => unported;
    fn remove_random_passenger(t: GPtr<u8>) = thiscall 0x6F6850 => unported;
    fn add_nearby_ped_as_random_passenger(t: GPtr<u8>) = thiscall 0x6F8170 => crate::train_passengers::add_nearby_ped_as_random_passenger;
    fn v_set_is_static(e: GPtr<u8>, s: u32) = thiscall vslot 0x10 => unported;
}

#[allow(clippy::too_many_arguments)]
pub fn calc_distance_native(
    px: f32,
    py: f32,
    pz: f32,
    mx: f32,
    my: f32,
    mz: f32,
    ignore: u8,
    out: GPtr<u8>,
) -> f64 {
    sa_world::world::mvpd_w2::game_logic_calc_distance_to_forbidden_train_crossing(
        px, py, pz, mx, my, mz, ignore, out,
    )
    .to_f64()
}

pub fn node_posn_native(n: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> {
    for k in 0..3isize {
        wr::<f32>(
            out,
            4 * k,
            xi(i32::from(rd::<i16>(n, 2 * k))).fmul_m(0.125).to_f32(),
        );
    }
    out
}

pub fn current_lighting_native(l: u8, scale: f32) -> f64 {
    sa_world::collision::mvpb_coll::col_lighting_get_current_lighting(l, scale).to_f64()
}

/// Phases B/C side of the stub 0x424100 (`xor al, al; ret`).
pub fn area_check_stub_native(_px: u32, _py: u32) -> u8 {
    0
}


fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_math::fpu::st0;

fn ts() -> f32 {
    TIME_STEP.get()
}

fn pow(base: X87, e: X87) -> X87 {
    st0(sa_core::orig::x87_binary(0x82_2130, base.to_f64(), e.to_f64()))
}

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

/// As the `fcomp 0; test ah, 5; jp; fchs` sequences compute it.
fn absx(v: X87) -> X87 {
    if ge(v, X87::zero()) { v } else { v.fchs() }
}

use sa_world::world::common::entity_pos as pos_ptr;
use crate::views::TrainFlags;
use sa_core::timer::TIME_MS;
use sa_world::views::VehicleFlags;
use sa_core::timer::TIME_STEP;
use sa_core::views::Entity;
use sa_core::views::PhysicalFlags;
use sa_core::views::MatrixLink;
use sa_core::views::EntityFlags;

fn heading(this: Train) -> X87 {
    let m = this.matrix().get();
    if m.is_null() {
        ld(this.into(), 0x10)
    } else {
        ld(m.into(), 0x10).fchs().fpatan(ld(m.into(), 0x14))
    }
}

/// A track node (10 bytes: int16 x, y, z in 1/8 units, uint16 distance in 1/3 units, lighting).
fn node(base: GPtr<u8>, i: u32) -> GPtr<u8> {
    base.byte_add(10 * i as isize)
}

fn node_dist(n: GPtr<u8>) -> X87 {
    xi(i32::from(rd::<u16>(n, 6))).fmul_m(ONE_THIRD.get())
}

fn node_coord(n: GPtr<u8>, k: isize) -> X87 {
    xi(i32::from(rd::<i16>(n, 2 * k))).fmul_m(ONE_EIGHTH.get())
}

fn for_each_carriage(this: GPtr<u8>, mut f: impl FnMut(GPtr<u8>)) {
    let mut t = this;
    loop {
        f(t);
        t = rd::<GPtr<u8>>(t, 0x5D4);
        if t.is_null() {
            break;
        }
    }
}

#[hook]
impl Train {
    /// The rail distance wraps to the track length; the node index walks (audio event 0x64 per
    /// node, index `% nodes` kept as int16 even when -1); position, orientation (forward between
    /// the front and back node points, right = forward x up, up = right x forward), lighting, move
    /// speed (`delta / timeStep`, clamped to ±2) and turn speed (heading delta wrapped to ±pi /
    /// timeStep, clamped to ±0.1; a train derailed this frame gets `ApplyMoveSpeed` backwards and
    /// the physics instead) follow, then the RW matrix, frame, sectors, entity flags, moving speed,
    /// the collision marking ahead of the end carriages and the ped danger scan.
    #[hook(addr = 0x6f86a0, conv = thiscall, name = "CTrain::ProcessControl", this = "CTrain",
           expect = "83 EC 7C 53 55 56",
           route = "split", hazards = "x87-transcendental,heap-writes",
           recs = "driving",
           note = "FPATAN headings via X87::fpatan; pow via orig::x87_binary; rand sites 0x6F8ECD and 0x6F8F36")]
    pub fn process_control(self) {
        self.vehicle_flags().byte_remove(VehicleFlags::WARNED_PEDS);
        audio_service(self.ptr().byte_add(0x138));
        if MODEL_VIEWER.get() != 0 {
            return;
        }
        // L48..L40: old position, L68: old heading
        let old = rv(pos_ptr(self.into()), 0);
        let old_heading = heading(self).to_f32();
        let track = usize::from(self.track_id().read() as u8) * 4;
        // L7c: track length, L70: nodes, L6c: node count
        let total = g::<f32>(0xC3_7FEC + track).read();
        let nodes = g::<GPtr<u8>>(0xC3_8024 + track).read();
        let count = i32::from(g::<i16>(0xC3_8014 + track).read());
        if self.train_flags().byte_intersects(TrainFlags::NOT_ON_A_RAIL_ROAD) {
            derailed(self, old);
            return;
        }
        let bl = rd::<u8>(self.ptr(), 0x5B8);
        if bl & 8 != 0 {
            front_carriage(self.into(), count, nodes);
        } else {
            let prev: Train = self.prev_carriage().get();
            let d = if !prev.is_null() {
                self.train_speed().write(f32::from_bits(prev.train_speed().read().to_bits()));
                ld(prev.into(), 0x5A8).fadd_m(self.length().read())
            } else {
                let p = pow(
                    X87::from_f64_exact(f64::from_bits(0x3FEF_AE14_8000_0000)),
                    x(ts()),
                );
                let s = p.fmul_m(self.train_speed().read());
                self.train_speed().write(s.to_f32());
                s.fmul_m(ts()).fadd_m(self.current_rail_distance().read())
            };
            self.current_rail_distance().write(d.to_f32());
            if bl & 1 != 0 && bl & 2 != 0 && self.model_index().read() == 0x23A && bl & 0x20 == 0 {
                passengers(self.into());
            }
        }

        // wrap the rail distance
        let tot = x(total);
        if !ge(ld(self.into(), 0x5A8), X87::zero()) {
            let mut v = ld(self.into(), 0x5A8);
            loop {
                v = v.fadd_m(total);
                if ge(v, X87::zero()) {
                    break;
                }
            }
            self.current_rail_distance().write(v.to_f32());
        }
        if !ld(self.into(), 0x5A8).fcom(tot).test_any(1) {
            let mut v = ld(self.into(), 0x5A8);
            loop {
                v = v.fsub_m(total);
                if v.fcom(tot).test_any(1) {
                    break;
                }
            }
            self.current_rail_distance().write(v.to_f32());
        }
        on_rails(self.into(), old, old_heading, total, nodes, count);
    }
}

fn front_carriage(this: GPtr<u8>, count: i32, nodes: GPtr<u8>) {
    let train = Train::from(this);
    let mut pad = get_pad(0);
    let d = GPtr::<u8>::from(train.driver().read());
    if !d.is_null() && ped_is_player(d) != 0 {
        pad = get_pad_from_player(GPtr::<u8>::from(train.driver().read()));
    }
    // L64: carriages pulled
    let n = find_num_carriages_pulled(this);
    let dl = rd::<u8>(this, 0x5B8);
    if dl & 0x40 == 0 {
        train.train_speed().write(ld(this, 0x5A4).fchs().to_f32());
    }
    if train.info().status().get() == 0 {
        let s = ld(this, 0x5A4);
        if !ge(absx(s), c(0x3A83_126F)) {
            train.train_brake().write(0.0);
            let a = i32::from(get_accelerate(pad) as u16 as i16);
            let b = i32::from(get_brake(pad) as u16 as i16);
            train.train_gas().write(xi(a - b).to_f32());
        } else if !le(ld(this, 0x5A4), X87::zero()) {
            let b = i32::from(get_brake(pad) as u16 as i16);
            train.train_brake().write(xi(b).to_f32());
            let a = i32::from(get_accelerate(pad) as u16 as i16);
            train.train_gas().write(xi(a).to_f32());
        } else {
            let b = i32::from(get_brake(pad) as u16 as i16);
            train.train_gas().write(xi(-b).to_f32());
            let a = i32::from(get_accelerate(pad) as u16 as i16);
            train.train_brake().write(xi(a).to_f32());
        }
    } else {
        station_schedule(this, dl);
    }
    if train.train_flags().byte_intersects(TrainFlags::FORCE_SLOW_DOWN) {
        forbidden_crossings(this.into());
    }
    let nf = xi(n.wrapping_add(3) as i32);
    let v = ld(this, 0x5B0)
        .fmul_m(ONE_OVER_256.get())
        .fmul_m(ts())
        .fmul_m(ONE_OVER_500.get())
        .fdiv(nf)
        .fadd_m(train.train_speed().read())
        .to_f32();
    train.train_speed().write(v);
    if ld(this, 0x5B4).fcom(X87::zero()).test_parity(0x44) {
        let b = ld(this, 0x5B4)
            .fmul_m(ONE_OVER_256.get())
            .fmul_m(ts())
            .fmul_m(THREE_FIVE_HUNDREDTHS.get())
            .fdiv(nf)
            .to_f32();
        if !ge(absx(x(v)), x(b)) {
            train.train_speed().write(0.0);
        } else if ge(x(v), X87::zero()) {
            train.train_speed().write(x(v).fsub_m(b).to_f32());
        } else {
            train.train_speed().write(x(v).fadd_m(b).to_f32());
        }
    }
    let p = pow(
        X87::from_f64_exact(f64::from_bits(0x3FEF_FDF3_C000_0000)),
        x(ts()),
    );
    let s = p.fmul_m(train.train_speed().read());
    train.train_speed().write(s.to_f32());
    if !train.train_flags().byte_intersects(TrainFlags::CLOCKWISE_DIRECTION) {
        train.train_speed().write(s.fchs().to_f32());
    }
    wr::<f32>(
        this,
        0x5A8,
        x(ts())
            .fmul_m(train.train_speed().read())
            .fadd_m(train.current_rail_distance().read())
            .to_f32(),
    );
    if train.info().status().get() != 0 {
        return;
    }
    let lim = g::<f32>(0x8D_4944).read();
    if !le(absx(ld(this, 0x5A4)), x(lim).fmul_m(NINETEEN_TWENTIETHS.get())) {
        start_shake(get_pad(0), 300, 0x46, 0);
        let p = rv(pos_ptr(this), 0);
        cam_shake(
            GPtr::from_addr(0xB6_F028),
            f32::from_bits(0x3DCC_CCCD),
            p.x,
            p.y,
            p.z,
        );
    }
    if le(absx(ld(this, 0x5A4)), x(g::<f32>(0x8D_4944).read())) {
        return;
    }
    // the curve test over the last three nodes
    let cur = u32::from(train.node_index().read() as u16);
    let mut p1 = cur as i32 - 1;
    if p1 < 0 {
        p1 = count;
    }
    let mut p2 = p1 - 1;
    if p2 < 0 {
        p2 = count;
    }
    let (n0, n1, n2) = (node(nodes, cur), node(nodes, p1 as u32), node(nodes, p2 as u32));
    let mut t1 = CVector::default();
    let mut t2 = CVector::default();
    let mut a = CVector::default();
    let ap = GPtr::from_raw(&mut a).cast::<u8>();
    let r1 = train_node_get_posn(n1, GPtr::from_raw(&mut t1).cast());
    let r0 = train_node_get_posn(n0, GPtr::from_raw(&mut t2).cast());
    vector_sub(ap, r0, r1);
    let mut b = CVector::default();
    let bp = GPtr::from_raw(&mut b).cast::<u8>();
    let r2 = train_node_get_posn(n2, GPtr::from_raw(&mut t2).cast());
    let r1 = train_node_get_posn(n1, GPtr::from_raw(&mut t1).cast());
    vector_sub(bp, r1, r2);
    vector_normalise(ap.cast::<[f32;3]>());
    vector_normalise(bp.cast::<[f32;3]>());
    let (a, b) = (rv(ap, 0), rv(bp, 0));
    let dot = x(b.z)
        .fmul_m(a.z)
        .fadd(x(b.x).fmul_m(a.x))
        .fadd(x(b.y).fmul_m(a.y));
    if ge(dot, x(g::<f32>(0x8D_4940).read())) {
        return;
    }
    let mut in_tunnel = false;
    let mut t = this;
    while !in_tunnel {
        in_tunnel = is_in_tunnel(t) != 0;
        t = rd::<GPtr<u8>>(t, 0x5D4);
        if t.is_null() {
            break;
        }
    }
    if in_tunnel {
        return;
    }
    for_each_carriage(this, |t| {
        wr::<u32>(t, 0x40, rd::<u32>(t, 0x40) & 0xFFFD_FFFB);
        wr::<u8>(t, 0x5B9, rd::<u8>(t, 0x5B9) | 1);
        v_set_is_static(t, 0);
    });
    physical_process_control(this);
}

fn station_schedule(this: GPtr<u8>, dl: u8) {
    let train = Train::from(this);
    let now = TIME_MS.get();
    // L78: the cruise speed as a float
    let cruise = xi(i32::from(train.auto_pilot().cruise_speed().read())).to_f32();
    let base: u32 = if train.train_flags().byte_intersects(TrainFlags::IS_STREAK_MODEL) {
        20000
    } else {
        10000
    };
    let dt = now.wrapping_sub(train.time_when_stopped_at_station().read());
    let target = if dt < base {
        if dl & 2 == 0 {
            for_each_carriage(this, |t| {
                wr::<u8>(t, 0x5B8, rd::<u8>(t, 0x5B8) | 6);
                wr::<u8>(t, 0x5CA, 0);
            });
        }
        X87::zero()
    } else if dt < base + 8000 {
        if dl & 2 != 0 {
            for_each_carriage(this, |t| {
                wr::<u8>(t, 0x5B8, rd::<u8>(t, 0x5B8) & 0xFB);
                wr::<u8>(t, 0x5CA, 4);
            });
        }
        X87::zero()
    } else if dt < base + 12000 {
        if dl & 2 != 0 {
            for_each_carriage(this, |t| {
                wr::<u8>(t, 0x5B8, rd::<u8>(t, 0x5B8) & 0xFD);
                wr::<u8>(t, 0x5CA, 4);
            });
        }
        x(cruise)
    } else if dl & 0x80 != 0 {
        let mut maxs = 0f32;
        if find_maximum_speed_to_stop_at_stations(this, GPtr::from_raw(&mut maxs)) != 0 {
            train.time_when_stopped_at_station().write(now);
            X87::zero()
        } else if !x(cruise).fcom(x(maxs)).test_parity(0x05) {
            x(cruise)
        } else {
            x(maxs)
        }
    } else {
        x(cruise)
    };
    let v = target
        .fmul_m(ONE_FIFTIETH.get())
        .fsub_m(train.train_speed().read());
    let one = c(0x3F80_0000);
    if !le(v, X87::zero()) {
        let mut g30 = v.fmul_m(THIRTY.get());
        if g30.fcom(one).test_parity(0x05) {
            g30 = one;
        }
        train.train_brake().write(0.0);
        train.train_gas().write(g30.fmul_m(TWO_HUNDRED_FIFTY_FIVE.get()).to_f32());
    } else {
        let mut b = v.fmul_m(MINUS_THIRTY.get());
        train.train_gas().write(0.0);
        if b.fcom(one).test_parity(0x05) {
            b = one;
        }
        train.train_brake().write(b.fmul_m(TWO_HUNDRED_FIFTY_FIVE.get()).to_f32());
    }
}

fn forbidden_crossings(this: Train) {
    let mut out = [0f32; 3];
    let op = GPtr::from_raw(out.as_mut_ptr()).cast::<u8>();
    let p = rv(pos_ptr(this.into()), 0);
    let v = rv(this.into(), 0x44);
    let d = st0(calc_distance_to_forbidden_train_crossing(
        p.x, p.y, p.z, v.x, v.y, v.z, 1, op,
    ));
    if ge(d, c(0x4366_0000)) {
        return;
    }
    let mut up = [0f32; 3];
    let u = get_top_direction(this.into(), GPtr::from_raw(up.as_mut_ptr())).cast::<u8>();
    let dot = x(out[2])
        .fmul_m(rd::<f32>(u, 8))
        .fadd(x(out[1]).fmul_m(rd::<f32>(u, 4)))
        .fadd(x(out[0]).fmul_m(rd::<f32>(u, 0)));
    let gas = this.train_gas().read();
    let r = if le(dot, X87::zero()) {
        max_f(0.0, gas).to_f64()
    } else {
        min_f(0.0f32.to_bits(), gas.to_bits()).to_f64()
    };
    this.train_gas().write(st0(r).to_f32());
    let p = rv(pos_ptr(this.into()), 0);
    let v = rv(this.into(), 0x44);
    let d = st0(calc_distance_to_forbidden_train_crossing(
        p.x, p.y, p.z, v.x, v.y, v.z, 0, op,
    ));
    if !ge(d, c(0x4366_0000)) {
        this.train_brake().write(f32::from_bits(0x4400_0000));
    }
}

fn passengers(this: GPtr<u8>) {
    let player_in = |this: GPtr<u8>| rd::<GPtr<u8>>(find_player_ped(-1), 0x58C) == this;
    if rd::<u8>(this, 0x5CA) == 0 {
        if player_in(this) {
            wr::<u8>(this, 0x5CB, rd::<u8>(this, 0x5CB) & 0xF0);
        } else {
            let r = rand_at(0x6F_8ECD) as u8;
            let cl = rd::<u8>(this, 0x5CB);
            let al = (r & 3).wrapping_add(1);
            wr::<u8>(this, 0x5CB, cl ^ ((al ^ cl) & 0xF));
        }
        wr::<u8>(this, 0x5CA, 1);
    }
    if rd::<u8>(this, 0x5CA) == 1 {
        remove_random_passenger(this);
        if rd::<u8>(this, 0x5CB) & 0xF == 0 {
            wr::<u8>(this, 0x5CA, 2);
        }
    }
    if rd::<u8>(this, 0x5CA) == 2 {
        let v = if player_in(this) {
            rd::<u8>(this, 0x5CB) & 0xF
        } else {
            let r = rand_at(0x6F_8F36) as u8;
            let dl = rd::<u8>(this, 0x5CB);
            ((((r & 3).wrapping_add(1)) << 4) & 0xF0) | (dl & 0xF)
        };
        wr::<u8>(this, 0x5CB, v);
        wr::<u8>(this, 0x5CA, 3);
    }
    if rd::<u8>(this, 0x5CA) == 3 && rd::<u8>(this, 0x5B8) & 4 != 0 {
        add_nearby_ped_as_random_passenger(this);
        let al = rd::<u8>(this, 0x5CB);
        if al & 0xF == al >> 4 {
            wr::<u8>(this, 0x5CA, 4);
        }
    }
}

fn on_rails(this: GPtr<u8>, old: CVector, old_heading: f32, total: f32, nodes: GPtr<u8>, count: i32) {
    let train = Train::from(this);
    let dist = || ld(this, 0x5A8);
    // the next node's distance as the walk compares it (the track length past the last node)
    let next_of = |idx: u32| -> (X87, u32) {
        let nx = (idx + 1) & 0xFFFF;
        if (nx as i32) < count {
            (node_dist(node(nodes, nx)), nx)
        } else {
            (x(total), 0)
        }
    };
    let mut idx = u32::from(train.node_index().read() as u16);
    let mut cur = node_dist(node(nodes, idx));
    let (mut nd, mut next) = next_of(idx);
    loop {
        let advance = !ge(dist(), cur) || !ge(nd, dist());
        if !advance {
            break;
        }
        let ni = if !le(cur, dist()) {
            idx as i32 - 1
        } else {
            idx as i32 + 1
        };
        train.node_index().write(((ni % count) as u16) as i16);
        add_audio_event(this.byte_add(0x138), 0x64, 0.0);
        idx = u32::from(train.node_index().read() as u16);
        cur = node_dist(node(nodes, idx));
        (nd, next) = next_of(idx);
    }
    // the first point
    let ci = u32::from(train.node_index().read() as u16);
    let (na, nb) = (node(nodes, ci), node(nodes, next));
    let cur = node_dist(na);
    let mut dd = node_dist(nb).fsub(cur);
    if !ge(dd, X87::zero()) {
        dd = dd.fadd_m(total);
    }
    let t = dist().fsub(cur).fdiv(dd);
    let it = c(0x3F80_0000).fsub(t);
    let p1x = node_coord(na, 0)
        .fmul(it)
        .fadd(node_coord(nb, 0).fmul(t))
        .to_f32();
    let p1y = node_coord(na, 1)
        .fmul(it)
        .fadd(node_coord(nb, 1).fmul(t))
        .to_f32();
    let p1z = node_coord(na, 2).fmul(it).fadd(node_coord(nb, 2).fmul(t));
    // the second point, the carriage length ahead
    let mi = crate::common::model_info(i32::from(train.model_index().read() as i16));
    let col = rd::<GPtr<u8>>(mi, 0x14);
    let mut d2 = ld(col, 0x10)
        .fsub_m(rd::<f32>(col, 4))
        .fadd_m(train.current_rail_distance().read());
    if !le(d2, x(total)) {
        d2 = d2.fsub_m(total);
    }
    let mut idx2 = ci;
    // L6c: the walk's current distance as stored
    let mut cur2 = node_dist(node(nodes, idx2)).to_f32();
    let (mut nd2, mut next2) = next_of(idx2);
    loop {
        let advance = !ge(d2, x(cur2)) || !le(d2, nd2);
        if !advance {
            break;
        }
        idx2 = ((idx2 as i32 + 1) % count) as u32 & 0xFFFF;
        cur2 = node_dist(node(nodes, idx2)).to_f32();
        (nd2, next2) = next_of(idx2);
    }
    let (ma, mb) = (node(nodes, idx2), node(nodes, next2));
    let c2 = node_dist(ma);
    let mut dd2 = node_dist(mb).fsub(c2);
    if !ge(dd2, X87::zero()) {
        dd2 = dd2.fadd_m(total);
    }
    // L78: the second interpolation factor as stored
    let t2 = d2.fsub(c2).fdiv(dd2).to_f32();
    let it2 = c(0x3F80_0000).fsub_m(t2);
    let p2x = node_coord(ma, 0).fmul(it2).fadd(node_coord(mb, 0).fmul_m(t2));
    let p2y = node_coord(mb, 1)
        .fmul_m(t2)
        .fadd(node_coord(ma, 1).fmul(it2))
        .to_f32();
    let p2z = node_coord(mb, 2)
        .fmul_m(t2)
        .fadd(node_coord(ma, 2).fmul(it2))
        .to_f32();
    let m = train.matrix().get();
    m.pos().x().write(x(p1x).fadd(p2x).fmul_m(HALF.get()).to_f32());
    wr::<f32>(
        GPtr::<u8>::from(train.matrix().read()),
        0x34,
        x(p2y).fadd_m(p1y).fmul_m(HALF.get()).to_f32(),
    );
    wr::<f32>(
        GPtr::<u8>::from(train.matrix().read()),
        0x38,
        x(p2z).fadd(p1z).fmul_m(HALF.get()).to_f32(),
    );
    let col = rd::<GPtr<u8>>(crate::common::model_info(i32::from(train.model_index().read() as i16)), 0x14);
    let h = train.handling_data().get();
    let m = GPtr::<u8>::from(train.matrix().read());
    wr::<f32>(
        m,
        0x38,
        ld(col, 8)
            .fchs()
            .fadd_m(h.suspension_lower_limit().read())
            .fadd_m(MatrixLink::from(m).pos().z().read())
            .to_f32(),
    );
    // L60: forward
    let mut fwd = CVector::new(
        p2x.fsub_m(p1x).to_f32(),
        x(p2y).fsub_m(p1y).to_f32(),
        x(p2z).fsub(p1z).to_f32(),
    );
    let fp = GPtr::from_raw(&mut fwd).cast::<u8>();
    vector_normalise(fp.cast::<[f32;3]>());
    if !train.train_flags().byte_intersects(TrainFlags::CLOCKWISE_DIRECTION) {
        let f = rv(fp, 0);
        fwd = CVector::new(
            x(f.x).fchs().to_f32(),
            x(f.y).fchs().to_f32(),
            x(f.z).fchs().to_f32(),
        );
    }
    let fp = GPtr::from_raw(&mut fwd).cast::<u8>();
    let mut zup = CVector::new(0.0, 0.0, 1.0);
    let mut tmp = CVector::default();
    let mut right = rv(
        cross_product(
            GPtr::from_raw(&mut tmp).cast(),
            fp,
            GPtr::from_raw(&mut zup).cast(),
        ),
        0,
    );
    let rp = GPtr::from_raw(&mut right).cast::<u8>();
    vector_normalise(rp.cast::<[f32;3]>());
    let mut tmp2 = CVector::default();
    let up = rv(cross_product(GPtr::from_raw(&mut tmp2).cast(), rp, fp), 0);
    let right = rv(rp, 0);
    let fwd = rv(fp, 0);
    let m = GPtr::<u8>::from(train.matrix().read());
    for (off, v) in [(0isize, right), (0x20, up), (0x10, fwd)] {
        wr::<f32>(GPtr::<u8>::from(train.matrix().read()), off, v.x);
        wr::<f32>(GPtr::<u8>::from(train.matrix().read()), off + 4, v.y);
        wr::<f32>(GPtr::<u8>::from(train.matrix().read()), off + 8, v.z);
    }
    let _ = m;
    let la = st0(get_current_lighting(get_lighting_from_collision(ma), 0.5).to_f64()).to_f32();
    let lb = st0(get_current_lighting(get_lighting_from_collision(mb), 0.5).to_f64());
    train.contact_surface_brightness().write(lb.fsub_m(la).fmul_m(t2).fadd_m(la).to_f32());
    // move speed from the position change
    let p = pos_ptr(this);
    let dz = ld(p, 8).fsub_m(old.z).to_f32();
    let inv = c(0x3F80_0000).fdiv_m(ts()).to_f32();
    let dx = ld(p, 0).fsub_m(old.x);
    let dy = ld(p, 4).fsub_m(old.y);
    train.move_speed().x().write(dx.fmul_m(inv).to_f32());
    train.move_speed().y().write(x(inv).fmul(dy).to_f32());
    train.move_speed().z().write(x(inv).fmul_m(dz).to_f32());
    let mut dh = heading(this.into()).fsub_m(old_heading);
    if !le(dh, c(0x4049_0FDB)) {
        dh = dh.fsub_m(TWO_PI.get());
    } else if !ge(dh, c(0xC049_0FDB)) {
        dh = dh.fadd_m(TWO_PI.get());
    }
    let tz = dh.fdiv_m(ts()).to_f32();
    train.turn_speed().x().write(0.0);
    train.turn_speed().y().write(0.0);
    train.turn_speed().z().write(tz);
    if train.train_flags().byte_intersects(TrainFlags::NOT_ON_A_RAIL_ROAD) {
        let neg = |this: GPtr<u8>, off: isize| {
            for k in 0..3isize {
                wr::<f32>(this, off + 4 * k, ld(this, off + 4 * k).fmul_m(MINUS_ONE.get()).to_f32());
            }
        };
        neg(this, 0x44);
        neg(this, 0x50);
        apply_move_speed(this);
        neg(this, 0x44);
        neg(this, 0x50);
        physical_process_control(this);
    } else {
        let clamp = |this: GPtr<u8>, off: isize, lo: u32, hi: u32| {
            let mut v = ld(this, off);
            if v.fcom(c(lo)).test_any(0x41) {
                v = c(lo);
            }
            if v.fcom(c(hi)).test_parity(0x05) {
                v = c(hi);
            }
            wr::<f32>(this, off, v.to_f32());
        };
        for k in 0..3isize {
            clamp(this, 0x44 + 4 * k, 0xC000_0000, 0x4000_0000);
        }
        for k in 0..3isize {
            clamp(this, 0x50 + 4 * k, 0xBDCC_CCCD, 0x3DCC_CCCD);
        }
    }
    let rw = train.rw_object().read();
    if !rw.is_null() {
        let frame = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let m = GPtr::<u8>::from(train.matrix().read());
        if m.is_null() {
            simple_transform_update_rw_matrix(this.byte_add(4), frame);
        } else {
            matrix_update_rw(m, frame);
        }
    }
    update_rw_frame(this.into());
    remove_and_add(this);
    train.flags().write(EntityFlags::from_bits_retain((train.flags().read().bits() & 0xFFFF_FFAF) | 0x20));
    let p = pos_ptr(this);
    let (ex, ey, ez) = (
        x(old.x).fsub_m(rd::<f32>(p, 0)),
        x(old.y).fsub_m(rd::<f32>(p, 4)),
        x(old.z).fsub_m(rd::<f32>(p, 8)),
    );
    wr::<f32>(
        this,
        0xD4,
        ex.fmul(ex).fadd(ey.fmul(ey)).fadd(ez.fmul(ez)).fsqrt().to_f32(),
    );
    if train.train_flags().byte_intersects(TrainFlags::IS_FRONT_CARRIAGE | TrainFlags::IS_LAST_CARRIAGE) {
        let col = rd::<GPtr<u8>>(crate::common::model_info(i32::from(train.model_index().read() as i16)), 0x14);
        let m = train.matrix().get();
        let my = ld(col, 0x10);
        let (ax, ay, az) = (
            my.fmul_m(m.forward().x().read()).to_f32(),
            my.fmul_m(m.forward().y().read()).to_f32(),
            my.fmul_m(m.forward().z().read()).to_f32(),
        );
        let p = pos_ptr(this);
        let (bx, by) = (x(ax).fadd_m(rd::<f32>(p, 0)), x(ay).fadd_m(rd::<f32>(p, 4)));
        let bz = x(az).fadd_m(rd::<f32>(p, 8)).to_f32();
        let t = ts();
        let tx = x(t).fmul_m(train.move_speed().x().read());
        let ty = x(t).fmul_m(train.move_speed().y().read()).to_f32();
        let tz = x(t).fmul_m(train.move_speed().z().read()).to_f32();
        let px = tx.fadd(bx).to_f32();
        let py = x(ty).fadd(by).to_f32();
        let pz = x(tz).fadd_m(bz).to_f32();
        mark_surrounding_entities_for_collision_with_train(px, py, pz, 3.0, this, 0);
    }
    if !train.vehicle_flags().byte_intersects(VehicleFlags::WARNED_PEDS) {
        scan_for_ped_danger(this);
    }
}

fn derailed(this: Train, old: CVector) {
    let _ = old;
    if (Entity::from(this).flags().read().bits() >> 4) & 1 == 0 && fake_physics(this.into()) {
        return;
    }
    physical_process_control(this.into());
    // L24: buoyancy turn point, L48: buoyancy force (over the old position slots)
    let mut turn = CVector::default();
    let mut force = CVector::default();
    let ok = process_buoyancy(
        GPtr::from_addr(0xC1_C890),
        this.into(),
        this.buoyancy_constant().read(),
        GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut turn).cast()),
        GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut force).cast()),
    );
    if ok == 0 {
        return;
    }
    this.physical_flags().write(PhysicalFlags::from_bits_retain(this.physical_flags().read().bits() | 0x800_0000));
    let step = if !c(0x3C23_D70A).fcom(x(ts())).test_any(0x41) {
        f32::from_bits(0x3C23_D70A)
    } else {
        ts()
    };
    let k = x(step)
        .fmul_m(this.mass().read())
        .fmul_m(ONE_OVER_125.get())
        .fdivr_m(force.z)
        .fmul_m(ONE_TWENTIETH.get())
        .fsubr_m(ONE.get());
    let p = pow(k, x(ts()));
    for off in (0x44isize..0x5C).step_by(4) {
        wr::<f32>(this.ptr(), off, p.fmul_m(rd::<f32>(this.ptr(), off)).to_f32());
    }
    apply_move_force(this.into(), force);
    apply_turn_force(this.into(), force, turn);
}

fn fake_physics(this: GPtr<u8>) -> bool {
    let train = Train::from(this);
    let (fl, tl, sl) = if train.info().status().get() != 0 {
        (c(0x3BC4_9BA6), 0x3AC4_9BA6u32, 0x3C75_C28Fu32)
    } else {
        (c(0x3B44_9BA6), 0x3A6B_EDFB, 0x3BA3_D70A)
    };
    let half = 0.5f32;
    let fx = ld(this, 0x74).fadd_m(train.move_speed().x().read());
    let fy = ld(this, 0x78).fadd_m(train.move_speed().y().read());
    let fz = ld(this, 0x7C).fadd_m(train.move_speed().z().read()).to_f32();
    train.force().x().write(fx.fmul_m(half).to_f32());
    train.force().y().write(fy.fmul_m(half).to_f32());
    train.force().z().write(x(fz).fmul_m(half).to_f32());
    let tx = ld(this, 0x50).fadd_m(train.torque().x().read());
    let ty = ld(this, 0x54).fadd_m(train.torque().y().read());
    let tz = ld(this, 0x58).fadd_m(train.torque().z().read()).to_f32();
    train.torque().x().write(tx.fmul_m(half).to_f32());
    train.torque().y().write(ty.fmul_m(half).to_f32());
    train.torque().z().write(x(tz).fmul_m(half).to_f32());
    let sq = |off: isize| {
        let (a, b, cc) = (ld(this, off), ld(this, off + 4), ld(this, off + 8));
        a.fmul(a).fadd(b.fmul(b)).fadd(cc.fmul(cc))
    };
    let f = fl.fmul_m(ts());
    let t = x(f32::from_bits(tl)).fmul_m(ts());
    let rest = !f.fmul(f).fcom(sq(0x74)).test_any(1)
        && !t.fmul(t).fcom(sq(0x80)).test_any(1)
        && !ge(ld(this, 0xD4), x(f32::from_bits(sl)))
        && !(!le(ld(this, 0xD8), X87::zero()) && {
            let e = GPtr::<u8>::from(train.damage_entity().read());
            !e.is_null() && rd::<u8>(e, 0x36) & 7 == 3
        });
    if !rest {
        train.fake_physics().write(0);
        return false;
    }
    let n = train.fake_physics().read().wrapping_add(1);
    train.fake_physics().write(n);
    if n <= 10 {
        return false;
    }
    let p = pos_ptr(this);
    if area_check_stub(rd::<u32>(p, 0), rd::<u32>(p, 4)) != 0 {
        return false;
    }
    if train.fake_physics().read() > 10 {
        train.fake_physics().write(10);
    }
    for off in [0x44isize, 0x48, 0x50, 0x4C, 0x54, 0x58] {
        wr::<u32>(this, off, 0);
    }
    skip_physics(this);
    true
}

pub const HOOKS: &[HookReg] = &[HOOK_TRAIN_PROCESS_CONTROL];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
