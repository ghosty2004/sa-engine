//! Vehicle functions on the MVP call path. Ported from
//! the 1.0 US bytes; gta-reversed and docs/re/specs/VEH as reading aids. Where they differ, the bytes
//! win.

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::rdata::{FOUR, HALF, ONE, ONE_THIRD, ONE_TENTH, ONE_FIFTH};
use sa_core::views::{MatrixLink};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;

use crate::common::{f32_of, g, rd, wr, x};

use crate::bindings::audio_add_event_entity;
use sa_world::bindings::dm_set_door_status;
use crate::bindings::door_process;
use crate::bindings::set_component_visibility;
use crate::bindings::spawn_flying_component;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_rotate;
use sa_core::bindings::matrix_update_rw;
use sa_world::bindings::audio_add_event;
use sa_world::bindings::multiply3x3 as multiply_3x3;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_scale;
use sa_world::bindings::vector_sub;
use crate::bindings::can_doors_be_damaged;
use sa_core::bindings::matrix_ctor_rw as matrix_ctor_attach;
use crate::bindings::damage_get_door_status as dm_get_door_status;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
orig! {
    fn door_process_impact(d: GPtr<u8>, v: GPtr<u8>, mf: GPtr<u8>, tf: GPtr<u8>, off: GPtr<u8>) -> u8 = thiscall 0x6F4540 => crate::door2::process_impact;
}

use sa_core::field::ptr_of as vp;
use sa_stream::views::ColModel;

fn vec_at(p: GPtr<u8>) -> CVector {
    CVector { x: rd::<f32>(p, 0), y: rd::<f32>(p, 4), z: rd::<f32>(p, 8) }
}

#[hook]
impl Automobile {
    /// `st = GetDoorStatus(door)`; no node frame: return. A stack CMatrix attached to the frame
    /// (+0x10): while closed and `CanDoorsBeDamaged()`, `ProcessImpact(this, moveForce +0x8B4,
    /// turnForce +0x8C0, Multiply3x3(m_matrix, pos))` opens it (status + 1). Only an open door (1
    /// or 3) continues: a second attached CMatrix; the bonnet (door 0, axis nibble +0x5C0 == 1)
    /// gains `angVel += ((s fz mz + s fy my) + s fx mx)` with `s = (sin(angle) + 0.1) * [0x8D31CC]`
    /// (the original adds 0.1 after the sine; gta-reversed adds it to the angle); `CDoor::Process`
    /// closing it sets status - 1 and audio event `door + 0x54`; the door angle goes into rotation
    /// axis +0x5C2 of a zero vector, `SetRotate`, position += the saved one, `UpdateRW`.
    #[hook(addr = 0x6A9D70, conv = thiscall, name = "CAutomobile::ProcessSwingingDoor", this = "CAutomobile", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes,x87-transcendental",
           note = "the door axis byte indexes the original's stack rotation vector; 3..5 hit the saved position (modelled), larger values write elsewhere in its frame (ignored)")]
    pub fn process_swinging_door(self, node: i32, door: i32) {
        let dm = self.ptr().byte_add(0x5A0);
        let mut st = dm_get_door_status(dm.into(), door) as u8;
        let frame = rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize);
        if frame.is_null() {
            return;
        }
        if st != 1 && st != 3 {
            if st >= 3 {
                return;
            }
            if x(self.damage_intensity().read()).fcom(x(100.0)).test_any(0x41) || door < 1 {
                return;
            }
            let s = self.info().status().get();
            if s != 0 && s != 3 {
                return;
            }
        }
        let door_obj = self.ptr().byte_add((door.wrapping_mul(3).wrapping_add(0xB7) as isize) * 8);
        let mut m1 = [0u32; 18];
        let m1p = GPtr::from_raw(m1.as_mut_ptr()).cast::<u8>();
        matrix_ctor_attach(m1p, frame.byte_add(0x10), 0);
        let mut pos = [rd::<f32>(m1p, 0x30), rd::<f32>(m1p, 0x34), rd::<f32>(m1p, 0x38)];
        let mut t = [0f32; 3];
        if (st == 0 || st == 2) && can_doors_be_damaged(self.into()) != 0 {
            multiply_3x3(vp(&mut t), GPtr::<u8>::from(self.matrix().read()), vp(&mut pos));
            if door_process_impact(door_obj, self.into(), self.ptr().byte_add(0x8B4), self.ptr().byte_add(0x8C0), vp(&mut t)) != 0 {
                st = st.wrapping_add(1);
                dm_set_door_status(dm, door as u32, u32::from(st));
            }
        }
        if st == 1 || st == 3 {
            let mut m2 = [0u32; 18];
            let m2p = GPtr::from_raw(m2.as_mut_ptr()).cast::<u8>();
            matrix_ctor_attach(m2p, rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize).byte_add(0x10), 0);
            // the original's frame: rotation vector [0..3] followed by the saved position [3..6]
            let mut rq = [0.0, 0.0, 0.0, rd::<f32>(m2p, 0x30), rd::<f32>(m2p, 0x34), rd::<f32>(m2p, 0x38)];
            if door == 0 && rd::<u8>(self.ptr(), 0x5C0) & 0xF == 1 {
                let mat: MatrixLink = self.matrix().get();
                let s = x(self.doors().at(0).angle().read())
                    .fsin()
                    .fadd_m(ONE_TENTH.get())
                    .fmul_m(g::<f32>(0x8D31CC).read());
                let sz = s.fmul_m(mat.forward().z().read()).fmul_m(self.move_speed().z().read());
                let sy = s.fmul_m(mat.forward().y().read()).fmul_m(self.move_speed().y().read());
                let sx = s.fmul_m(mat.forward().x().read()).fmul_m(self.move_speed().x().read());
                self.doors().at(0).ang_vel().write(f32_of(sz.fadd(sy).fadd(sx).fadd_m(self.doors().at(0).ang_vel().read())));
            }
            let mut t2 = [0f32; 3];
            let qp = GPtr::from_raw(rq.as_mut_ptr()).cast::<u8>().byte_add(12);
            multiply_3x3(vp(&mut t2), GPtr::<u8>::from(self.matrix().read()), qp);
            if door_process(door_obj, self.into(), self.ptr().byte_add(0x8B4), self.ptr().byte_add(0x8C0), vp(&mut t2)) != 0 {
                st = st.wrapping_sub(1);
                dm_set_door_status(dm, door as u32, u32::from(st));
                audio_add_event(self.ptr().byte_add(0x138), (door + 0x54) as u32, 0.0);
            }
            let axis = usize::from(rd::<u8>(door_obj, 0xA));
            if axis < 6 {
                rq[axis] = rd::<f32>(door_obj, 0xC);
            }
            matrix_set_rotate(m2p, rq[0], rq[1], rq[2]);
            for (k, qk) in rq[3..].iter().enumerate() {
                let off = 0x30 + 4 * k as isize;
                wr::<f32>(m2p, off, f32_of(x(rd::<f32>(m2p, off)).fadd_m(*qk)));
            }
            matrix_update_rw(m2p);
            if door == 0 && self.doors().at(0).door_state().read() == 1 {
                let mat: MatrixLink = self.matrix().get();
                let d = x(self.move_speed().z().read())
                    .fmul_m(mat.forward().z().read())
                    .fadd(x(self.move_speed().y().read()).fmul_m(mat.forward().y().read()))
                    .fadd(x(self.move_speed().x().read()).fmul_m(mat.forward().x().read()));
                if !d.fcom(x(f32::from_bits(0x3ECC_CCCD))).test_any(0x41) {
                    let obj = spawn_flying_component(self.into(), 0x10, 2);
                    audio_add_event_entity(self.ptr().byte_add(0x138), 0x5D, obj);
                    set_component_visibility(self.into(), self.car_nodes().at(16).read().into(), 0);
                    dm_set_door_status(dm, 0, 4);
                    if !obj.is_null() {
                        let r = crate::common::rand_at(0x6AA09B);
                        let mat: MatrixLink = self.matrix().get();
                        let (mut u, mut rt, mut m, mut a, mut out) = ([0f32; 3], [0f32; 3], [0f32; 3], [0f32; 3], [0f32; 3]);
                        vector_scale(vp(&mut u), 0.5, mat.ptr().byte_add(0x20));
                        vector_scale(vp(&mut rt), f32::from_bits(0x3DCC_CCCD), mat.into());
                        vector_scale(vp(&mut m), f32::from_bits(0x3ECC_CCCD), self.ptr().byte_add(0x44));
                        if r & 1 != 0 {
                            vector_add(vp(&mut a), vp(&mut m), vp(&mut rt));
                        } else {
                            vector_sub(vp(&mut a), vp(&mut m), vp(&mut rt));
                        }
                        vector_add(vp(&mut out), vp(&mut a), vp(&mut u));
                        for (k, v) in out.iter().enumerate() {
                            wr::<f32>(obj, 0x44 + 4 * k as isize, *v);
                        }
                        let mat: MatrixLink = self.matrix().get();
                        let mut f = [0f32; 3];
                        vector_scale(vp(&mut f), 10.0, mat.ptr().byte_add(0x20));
                        let point = vec_at(mat.ptr().byte_add(0x10));
                        apply_turn_force(obj, CVector { x: f[0], y: f[1], z: f[2] }, point);
                    }
                }
            }
            matrix_dtor(m2p);
        }
        matrix_dtor(m1p);
    }
}

use crate::bindings::find_closest_track_node;
use crate::bindings::train_find_position_on_track_from_coors;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::matrix_set_translate;
use sa_world::bindings::add_ped_in_car;
use sa_world::bindings::set_ped_decision_maker_type as intel_set_ped_decision_maker_type;
use crate::bindings::train_ctor;
use sa_world::bindings::world_add;
use sa_world::bindings::world_remove;
use crate::bindings::vehicle_new;
orig! {
    fn process_control_virtual(v: GPtr<u8>) = thiscall vslot 0x28 => unported;
}

/// Of the model of `t` (model info +0x14, +0x10 / +4), x87.
fn carriage_length(t: GPtr<u8>) -> sa_math::x87::X87 {
    let cm = rd::<GPtr<u8>>(crate::common::model_info(rd::<i16>(t, 0x22) as i32), 0x14);
    x(rd::<f32>(cm, 0x10)).fsub_m(rd::<f32>(cm, 4))
}

/// A negative node is found with `FindClosestTrackNode(posn, &track)`; `rd = node dist (u16) *
/// 0.33333334` (f32). For each model of config 0x8D44F8 + type * 0x40 (until 0): `new CTrain(m, 4)`
/// (null when the pool is full; then the matrix use crashes as in the original), `SetTranslate(0,
/// 0, 0)`, status 4, node index (u16), `bIsLocked`, mission/clockwise bits (5/6 of +0x5B8), rail
/// distance = rd, track id. Mission trains lose bStopsAtStations; the first carriage of a mission
/// train is placed at posn and `FindPositionOnTrackFromCoors()`; the first carriage gets length 0;
/// later ones `length = -len(this)`, `rd -= len` (clockwise) or `length = len(prev)`, `rd += len`.
#[hook(addr = 0x6F7550, conv = cdecl, name = "CTrain::CreateMissionTrain", expect = "6A FF 68 3B 8B 84 00",
       route = "L2", hazards = "heap-writes",
       note = "the original keeps node/track/clockwise-bits in its own argument slots; the port uses locals")]
#[allow(clippy::too_many_arguments)]
pub fn create_mission_train(
    px: f32,
    py: f32,
    pz: f32,
    clockwise: u8,
    kind: u32,
    out_first: GPtr<GPtr<u8>>,
    out_last: GPtr<GPtr<u8>>,
    node: i32,
    track: i32,
    is_mission: u8,
) {
    let mut node = node;
    let mut track_cell = [track];
    if node < 0 {
        node = find_closest_track_node(px, py, pz, GPtr::from_raw(track_cell.as_mut_ptr()));
    }
    let track = track_cell[0];
    let nodes = g::<u32>(0xC38024 + 4 * track as usize).read();
    let dist = g::<u16>(nodes.wrapping_add((node as u32).wrapping_mul(10)) as usize + 6).read();
    let mut rd_ = f32_of(crate::common::xi(i32::from(dist)).fmul_m(ONE_THIRD.get()));
    let mut cfg = 0x8D44F8usize.wrapping_add((kind as usize).wrapping_mul(0x40));
    let mut arr = [GPtr::<u8>::NULL; 16];
    let mut count = 0usize;
    let mut prev = GPtr::<u8>::NULL;
    let mission_bit = (is_mission & 1) << 5;
    let cw_bit = (clockwise & 1) << 6;
    while g::<u32>(cfg).read() != 0 {
        let mem = vehicle_new(0x6AC);
        let t = if mem.is_null() { GPtr::NULL } else { train_ctor(mem, ((g::<u32>(cfg).read()) as i32) as u32, 4) };
        matrix_set_translate(rd::<GPtr<u8>>(t, 0x14), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0));
        let st = (rd::<u8>(t, 0x36) & 7) | 0x20;
        wr::<u16>(t, 0x5A0, node as u16);
        let mut f = rd::<u8>(t, 0x5B8);
        wr::<u8>(t, 0x36, st);
        let l = rd::<u8>(t, 0x428) | 8;
        f = (f & 0xDF) | mission_bit;
        wr::<u8>(t, 0x428, l);
        f = (f & 0xBF) | cw_bit;
        wr::<f32>(t, 0x5A8, rd_);
        wr::<u8>(t, 0x5B8, f);
        wr::<u8>(t, 0x5C0, track as u8);
        if is_mission != 0 {
            wr::<u8>(t, 0x5B8, f & 0x7F);
        }
        if prev.is_null() {
            if is_mission != 0 {
                let m = rd::<GPtr<u8>>(t, 0x14);
                if !m.is_null() {
                    wr::<f32>(m, 0x30, px);
                    wr::<f32>(rd::<GPtr<u8>>(t, 0x14), 0x34, py);
                    wr::<f32>(rd::<GPtr<u8>>(t, 0x14), 0x38, pz);
                } else {
                    wr::<f32>(t, 8, py);
                    wr::<f32>(t, 4, px);
                    wr::<f32>(t, 0xC, pz);
                }
                train_find_position_on_track_from_coors(t);
            }
            wr::<u32>(t, 0x5AC, 0);
        } else if clockwise != 0 {
            let len = carriage_length(t);
            wr::<f32>(t, 0x5AC, f32_of(len.fchs()));
            rd_ = f32_of(x(rd_).fsub(len));
        } else {
            let len = carriage_length(prev);
            wr::<f32>(t, 0x5AC, f32_of(len));
            rd_ = f32_of(len.fadd_m(rd_));
        }
        arr[count & 0xF] = t;
        count += 1;
        let dl = rd::<u8>(t, 0x5B8);
        if prev.is_null() {
            wr::<u8>(t, 0x5B8, dl | 8);
            if !out_first.is_null() {
                out_first.write(t);
            }
        } else {
            let cl = rd::<u8>(t, 0x42A) | 2;
            wr::<u8>(t, 0x5B8, dl & 0xF7);
            wr::<u8>(t, 0x42A, cl);
            wr::<u8>(prev, 0x5B8, rd::<u8>(prev, 0x5B8) & 0xEF);
        }
        wr::<u8>(t, 0x5B8, rd::<u8>(t, 0x5B8) | 0x10);
        if !out_last.is_null() {
            out_last.write(t);
        }
        wr::<GPtr<u8>>(t, 0x5D0, prev);
        if !prev.is_null() {
            entity_register_reference(prev.into(), t.byte_add(0x5D0));
        }
        wr::<u32>(t, 0x5D4, 0);
        if !prev.is_null() {
            wr::<GPtr<u8>>(prev, 0x5D4, t);
            entity_register_reference(t.into(), prev.byte_add(0x5D4));
        }
        process_control_virtual(t);
        prev = t;
        cfg += 4;
    }
    for i in (0..count.min(16)).rev() {
        world_remove(arr[i]);
        world_add(arr[i]);
    }
    let first = out_first.read();
    if rd::<u16>(first, 0x22) != 0x1C1 {
        add_ped_in_car(first, 1, -1, 0, 0, 0);
        let first = out_first.read();
        if !first.is_null() {
            let driver = rd::<GPtr<u8>>(first, 0x460);
            if !driver.is_null() {
                intel_set_ped_decision_maker_type(rd::<GPtr<u8>>(driver, 0x47C), 6);
            }
        }
    }
    let first = out_first.read();
    let mut streak = 0u8;
    let mut c = first;
    while !c.is_null() {
        if rd::<u16>(c, 0x22) == 0x21A {
            streak = 1;
            break;
        }
        c = rd::<GPtr<u8>>(c, 0x5D4);
    }
    let mut c = first;
    while !c.is_null() {
        wr::<u8>(c, 0x5B9, (rd::<u8>(c, 0x5B9) & 0xFB) | (streak << 2));
        c = rd::<GPtr<u8>>(c, 0x5D4);
    }
}

use sa_core::bindings::memory_malloc;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_stream::bindings::get_wheel_posn;
use crate::bindings::get_vehicle_appearance;

/// Of the vector at `p` (x87).
fn mag3(p: GPtr<u8>) -> sa_math::x87::X87 {
    let (vx, vy, vz) = (x(rd::<f32>(p, 0)), x(rd::<f32>(p, 4)), x(rd::<f32>(p, 8)));
    vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt()
}

#[hook]
impl Automobile {
    /// The RHINO interpolates lines 4..7 / 8..11 between lines 0/1 and 2/3 at t = 0.2..0.8 with the
    /// original's mix of f32 and x87 intermediates.
    #[hook(addr = 0x6A65D0, conv = thiscall, name = "CAutomobile::SetupSuspensionLines", this = "CAutomobile", expect = "83 EC 5C 53 55 56 57",
           route = "L2", hazards = "heap-writes,x87-transcendental")]
    pub fn setup_suspension_lines(self) {
        let mi = crate::common::model_info((self.model_index().read() as i16) as i32);
        let cm = get_col_model(self.into());
        let cd = GPtr::<u8>::from(ColModel::from(cm).col_data().read());
        let mut fresh = false;
        if rd::<u32>(cd, 0x10) == 0 {
            wr::<u8>(cd, 6, if self.model_index().read() == 0x1B0 { 0xC } else { 4 });
            let n = rd::<i8>(cd, 6) as i32;
            let p = memory_malloc((n << 5) as u32, 0);
            wr::<GPtr<u8>>(cd, 0x10, p);
            fresh = true;
        }
        let lines = || rd::<GPtr<u8>>(cd, 0x10);
        let hd = || Vehicle::from(self).handling_data().read();
        for i in 0..4isize {
            let mut p = [0f32; 3];
            get_wheel_posn(mi, i as i32, vp(&mut p), 0);
            if (self.sub_kind().read().into_raw() as u32) == 2 {
                let c = f32::from_bits(0x3E19_999A);
                p[0] = if !x(p[0]).fcom(x(0.0)).test_any(0x41) { f32_of(x(p[0]).fadd_m(c)) } else { f32_of(x(p[0]).fsub_m(c)) };
            }
            self.wheel_position().at(i as usize).write(p[2]);
            p[2] = f32_of(x(p[2]).fadd_m(rd::<f32>(hd(), 0xB8)));
            let l = lines().byte_add(i * 0x20);
            wr::<f32>(l, 0, p[0]);
            wr::<f32>(l, 4, p[1]);
            wr::<f32>(l, 8, p[2]);
            let size = rd::<f32>(mi, if i == 0 || i == 2 { 0x40 } else { 0x44 });
            let h = hd();
            let ez = x(rd::<f32>(h, 0xBC)).fsub_m(rd::<f32>(h, 0xB8)).fsub(x(size).fmul_m(HALF.get())).fadd_m(p[2]);
            p[2] = f32_of(ez);
            let e = lines().byte_add(i * 0x20 + 0x10);
            wr::<f32>(e, 0, p[0]);
            wr::<f32>(e, 4, p[1]);
            wr::<f32>(e, 8, p[2]);
            let h = hd();
            self.suspension_spring_length().at(i as usize).write(f32_of(x(rd::<f32>(h, 0xB8)).fsub_m(rd::<f32>(h, 0xBC))));
            let l = lines().byte_add(i * 0x20);
            self.suspension_line_length().at(i as usize).write(f32_of(x(rd::<f32>(l, 8)).fsub_m(rd::<f32>(l, 0x18))));
        }
        if get_vehicle_appearance(self.into()) != 5 {
            get_vehicle_appearance(self.into());
        }
        let h = hd();
        let k = || x(rd::<f32>(h, 0xAC)).fmul_m(FOUR.get()).fdivr_m(ONE.get()).fsubr_m(ONE.get());
        let front = k()
            .fmul_m(self.suspension_spring_length().at(0).read())
            .fadd(x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()).fsub_m(rd::<f32>(lines(), 8)));
        self.front_height_above_road().write(f32_of(front));
        let rear = k()
            .fmul_m(self.suspension_spring_length().at(3).read())
            .fadd(x(rd::<f32>(mi, 0x44)).fmul_m(HALF.get()).fsub_m(rd::<f32>(lines(), 0x68)));
        self.rear_height_above_road().write(f32_of(rear));
        for i in 0..4isize {
            let size = rd::<f32>(mi, if i == 0 || i == 2 { 0x40 } else { 0x44 });
            self.wheel_position().at(i as usize).write(f32_of(x(size).fmul_m(HALF.get()).fsub_m(self.front_height_above_road().read())));
        }
        let l0 = lines();
        if !x(rd::<f32>(l0, 0x18)).fcom(x(ColModel::from(cm).bound_box().min().z().read())).test_parity(0x05) {
            ColModel::from(cm).bound_box().min().z().bits().write(rd::<u32>(l0, 0x18));
        }
        let mn = mag3(cm);
        let mx = mag3(cm.byte_add(0xC));
        let r = if !mn.fcom(mx).test_any(0x41) { mn } else { mag3(cm.byte_add(0xC)) };
        if !r.fcom(x(ColModel::from(cm).bound_sphere().radius().read())).test_any(0x41) {
            ColModel::from(cm).bound_sphere().radius().write(f32_of(r));
        }
        if self.model_index().read() == 0x1B9 {
            ColModel::from(cm).bound_sphere().radius().write(2.0);
            let mut j: i16 = 0;
            while j < rd::<i16>(cd, 0) {
                wr::<u32>(rd::<GPtr<u8>>(cd, 8), j as isize * 0x14 + 0xC, 0x3E99_999A);
                j += 1;
            }
        }
        if HandlingData::from(hd()).model_flags().read().contains(HandlingModelFlags::FORCE_GROUND_CLEARANCE) && fresh {
            let base = if self.model_index().read() == 0x23B { f32::from_bits(0x3DF5_C28F) } else { 0.25 };
            let d = f32_of(x(base).fsub_m(self.front_height_above_road().read()));
            let c04 = f32::from_bits(0x3ECC_CCCD);
            let mut j = 0i32;
            while j < i32::from(rd::<i16>(cd, 0)) {
                let s = rd::<GPtr<u8>>(cd, 8).byte_add(j as isize * 0x14);
                if !x(rd::<f32>(s, 8)).fsub_m(rd::<f32>(s, 0xC)).fcom(x(d)).test_parity(0x05) {
                    if !x(rd::<f32>(s, 0xC)).fcom(x(c04)).test_any(0x41) {
                        let v = x(rd::<f32>(s, 8)).fsub_m(d);
                        let v = if !x(c04).fcom(v).test_any(0x41) { x(c04) } else { v };
                        wr::<f32>(s, 0xC, f32_of(v));
                    }
                    let s = rd::<GPtr<u8>>(cd, 8).byte_add(j as isize * 0x14);
                    wr::<f32>(s, 8, f32_of(x(d).fadd_m(rd::<f32>(s, 0xC))));
                }
                j += 1;
            }
        }
        if self.model_index().read() != 0x1B0 {
            return;
        }
        let mut dst = 0isize;
        for src in [0isize, 0x40] {
            for k in 1..=4 {
                let t = crate::common::xi(k).fmul_m(ONE_FIFTH.get());
                let u = x(ONE.get()).fsub(t);
                let l = lines().byte_add(src);
                let tx = t.fmul_m(rd::<f32>(l, 0x20));
                let ty = t.fmul_m(rd::<f32>(l, 0x24));
                let az = f32_of(t.fmul_m(rd::<f32>(l, 0x28)));
                let ux = u.fmul_m(rd::<f32>(l, 0));
                let cy = f32_of(u.fmul_m(rd::<f32>(l, 4)));
                let cz = f32_of(u.fmul_m(rd::<f32>(l, 8)));
                let out = lines().byte_add(dst + 0x80);
                wr::<f32>(out, 0, f32_of(ux.fadd(tx)));
                wr::<f32>(out, 4, f32_of(x(cy).fadd(ty)));
                wr::<f32>(out, 8, f32_of(x(cz).fadd_m(az)));
                let l = lines().byte_add(src);
                let bx = f32_of(t.fmul_m(rd::<f32>(l, 0x30)));
                let by = f32_of(t.fmul_m(rd::<f32>(l, 0x34)));
                let bz = f32_of(t.fmul_m(rd::<f32>(l, 0x38)));
                let ex = f32_of(u.fmul_m(rd::<f32>(l, 0x10)));
                let ey = f32_of(u.fmul_m(rd::<f32>(l, 0x14)));
                let ez = u.fmul_m(rd::<f32>(l, 0x18));
                let out = lines().byte_add(dst + 0x90);
                wr::<f32>(out, 0, f32_of(x(ex).fadd_m(bx)));
                wr::<f32>(out, 4, f32_of(x(ey).fadd_m(by)));
                wr::<f32>(out, 8, f32_of(ez.fadd_m(bz)));
                dst += 0x20;
            }
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PROCESS_SWINGING_DOOR, HOOK_CREATE_MISSION_TRAIN, HOOK_AUTOMOBILE_SETUP_SUSPENSION_LINES];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
