//! `CBoat`. Ported from the 1.0 US bytes; gta-reversed
//! and docs/re/specs/VEH as reading aids.
//!
//! Wake trail: `+0x644` point count (u16), `+0x648 + 8 * i` point x/y, `+0x748 + 4 * i` lifetime,
//! `+0x7C8 + i` intensity byte (32 entries each).

use crate::rdata::{MINUS_FIFTEEN, THOUSAND_872184};
use sa_core::rdata::{HALF, ONE, HUNDRED, SIX_THOUSAND_FOUR_HUNDRED, ZERO, ONE_HUNDREDTH};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::Boat;
use sa_core::views::PhysicalFlags;
use sa_world::views::{Vehicle, VehicleKind};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{ftol32, g, jp5, rd, wr, x};
use sa_pop::globals::WAKE_LIFETIME;
pub use sa_pop::globals::FRAME_WAKE_GENERATING_BOATS;


sa_core::globals! {
    list GLOBALS;
    pub(crate) static MIN_WAKE_INTERVAL @ 0x8D393C: f32 = 2.0;
}

pub use crate::bindings::audio_initialise;
pub use sa_pop::bindings::get_boat_pointer;
pub use crate::bindings::get_flying_pointer;
pub use crate::bindings::vehicle_ctor;
pub use crate::bindings::vehicle_delete;
pub use crate::bindings::vehicle_destructor;
pub use crate::bindings::vehicle_set_model_index;
pub use sa_input::bindings::get_pad;
pub use sa_stream::bindings::choose_vehicle_colour;
pub use sa_stream::bindings::fill_frame_array;
pub use sa_world::bindings::audio_terminate;
pub use sa_world::bindings::fx_kill;
pub use sa_world::bindings::pad_get_accelerate;
pub use sa_world::bindings::pad_get_brake;
pub use sa_world::bindings::pad_get_steering_left_right;
orig! {
    pub fn boat_destructor_o(b: GPtr<u8>) = thiscall 0x6F00F0 => crate::views::Boat::destructor_port;
}


#[hook]
impl Boat {
    #[hook(addr = 0x6F00F0, conv = thiscall, name = "CBoat::Destructor", expect = "6A FF 68 F8 88 84 00", this = "CBoat")]
    pub fn destructor(self) {
        self.vtable().write(0x0087_21A0);
        for off in [0x57C, 0x628, 0x62C] {
            let fx = rd::<GPtr<u8>>(self.ptr(), off);
            if !fx.is_null() {
                fx_kill(fx);
                wr::<u32>(self.ptr(), off, 0);
            }
        }
        audio_terminate(self.ptr().byte_add(0x138));
        vehicle_destructor(self.into());
    }

    #[hook(addr = 0x6F1120, conv = thiscall, name = "CBoat::`scalar deleting destructor'", expect = "56 8B F1 E8 C8 EF FF FF", this = "CBoat")]
    pub fn scalar_deleting_dtor(self, flags: u32) -> Boat {
        boat_destructor_o(self.into());
        if flags & 1 != 0 {
            vehicle_delete(self.into());
        }
        self
    }

    /// Otherwise, when the boat moved more than `MIN_WAKE_INTERVAL.ptr().addr()` from the newest point (squared,
    /// `dy² + dx²`, matrix position or `+4` without a matrix), the points shift up by one (at most
    /// 31 for status 0, 20 for `+0x4A4 == 2`, else 15 entries move) and the new point goes to 0;
    /// the count grows up to 32.
    #[hook(addr = 0x6F2550, conv = thiscall, name = "CBoat::AddWakePoint", expect = "53 56 8B F1 D9 46 4C", this = "CBoat")]
    pub fn add_wake_point(self, px: u32, py: u32, _pz: u32) {
        let (vz, vy, vx) = (
            x(self.move_speed().z().read()),
            x(self.move_speed().y().read()),
            x(self.move_speed().x().read()),
        );
        let speed = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt();
        let intensity = ftol32(speed.fmul_m(HUNDRED.get())) as u8;
        if !x(self.wake_pt_counters().at(0).read())
            .fcom(x(ZERO.get()))
            .test_parity(0x41)
        {
            self.wake_boat_speed().at(0).write(intensity);
            self.wake_coords().at(0).x().write(f32::from_bits(px));
            self.wake_coords().at(0).y().write(f32::from_bits(py));
            self.wake_pt_counters().at(0).write(f32::from_bits(WAKE_LIFETIME.ptr().cast::<u32>().read()));
            self.num_wake_coords().write(1);
            return;
        }
        let m: MatrixLink = self.matrix().get();
        let pos = if m.is_null() {
            self.ptr().byte_add(4)
        } else {
            m.ptr().byte_add(0x30)
        };
        let dy = x(rd::<f32>(pos, 4)).fsub_m(self.wake_coords().at(0).y().read());
        let dy2 = dy.fmul(x(rd::<f32>(pos, 4)).fsub_m(self.wake_coords().at(0).y().read()));
        let dx = x(rd::<f32>(pos, 0)).fsub_m(self.wake_coords().at(0).x().read());
        let dx2 = dx.fmul(x(rd::<f32>(pos, 0)).fsub_m(self.wake_coords().at(0).x().read()));
        let sum = dy2.fadd(dx2);
        let mi = MIN_WAKE_INTERVAL.get();
        if jp5(x(mi).fmul_m(mi), sum) {
            return;
        }
        let count = self.num_wake_coords().read();
        let limit: u16 = if self.info().status().get() == 0 {
            0x1F
        } else if self.created_by().read() == 2 {
            0x14
        } else {
            0xF
        };
        let n = if count >= limit { limit } else { count };
        let mut k = isize::from(n as u8);
        while k > 0 {
            self.wake_coords().at(k as usize).x().bits().write(rd::<u32>(self.ptr(), 0x640 + 8 * k));
            self.wake_coords().at(k as usize).y().bits().write(rd::<u32>(self.ptr(), 0x644 + 8 * k));
            self.wake_pt_counters().at(k as usize).bits().write(rd::<u32>(self.ptr(), 0x744 + 4 * k));
            wr::<u8>(self.ptr(), 0x7C8 + k, rd::<u8>(self.ptr(), 0x7C7 + k));
            k -= 1;
        }
        self.wake_coords().at(0).x().write(f32::from_bits(px));
        let count = self.num_wake_coords().read();
        self.wake_coords().at(0).y().write(f32::from_bits(py));
        self.wake_pt_counters().at(0).write(f32::from_bits(WAKE_LIFETIME.ptr().cast::<u32>().read()));
        self.wake_boat_speed().at(0).write(intensity);
        if count < 0x20 {
            self.num_wake_coords().write(count + 1);
        }
    }

    #[hook(addr = 0x6F2940, conv = thiscall, name = "CBoat::Constructor", expect = "6A FF E9 6B F9 D0 FF", this = "CBoat")]
    pub fn constructor(self, mi: u32, created_by: u32) -> Boat {
        vehicle_ctor(self.into(), created_by);
        self.vtable().write(0x0087_21A0);
        for k in 0..6 {
            wr::<u32>(self.ptr(), 0x5E0 + 4 * k, 0);
        }
        let mip = g::<GPtr<u8>>(0xA9B0C8 + 4 * mi as usize).read();
        let hid = i32::from(rd::<i16>(mip, 0x4A)) as u32;
        self.sub_kind().write(VehicleKind::from_raw(5_i32));
        self.kind().write(VehicleKind::from_raw(5_i32));
        for off in [0x610, 0x614, 0x618, 0x61C, 0x620, 0x624] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.pad_num().write(0);
        for off in [0x5A0, 0x5A4, 0x5A8] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.next_talk_timer().write(TIME_MS.get());
        vehicle_set_model_index(self.into(), mi);
        for k in 0..0xC {
            self.boat_nodes().at(k as usize).clear();
        }
        fill_frame_array(self.rw_object().read(), self.ptr().byte_add(0x5B0));
        let h = GPtr::<u8>::from_addr(0xC2B9DC + 0xE0 * (hid & 0xFF) as usize);
        Vehicle::from(self).handling_data().write(h);
        self.handling_flags_int_value().write((rd::<u32>(h, 0xD0)) as i32);
        let mgr = GPtr::<u8>::from_addr(0xC2B9C8);
        let fp = get_flying_pointer(mgr, hid);
        Vehicle::from(self).flying_handling_data().write(fp);
        let bp = get_boat_pointer(mgr, hid as u8);
        self.boat_handling().set(bp.into());
        choose_vehicle_colour(
            mip,
            self.ptr().byte_add(0x434),
            self.ptr().byte_add(0x435),
            self.ptr().byte_add(0x436),
            self.ptr().byte_add(0x437),
            1,
        );
        let h = Vehicle::from(self).handling_data().read();
        let k = HALF.get();
        self.mass().write(f32::from_bits(rd::<u32>(h, 4)));
        self.turn_mass().write(x(rd::<f32>(h, 0xC)).fmul_m(k).to_f32());
        for i in 0..3 {
            wr::<u32>(self.ptr(), 0xA4 + 4 * i, rd::<u32>(h, 0x14 + 4 * i));
        }
        self.elasticity().write(f32::from_bits(0x3DCC_CCCD));
        self.buoyancy_constant().write(f32::from_bits(rd::<u32>(h, 0x24)));
        if !crate::common::jne_mask(x(rd::<f32>(h, 0x10)), x(ONE_HUNDREDTH.get()), 0x41) {
            let v = x(rd::<f32>(h, 0x10)).fdiv_m(THOUSAND_872184.get()).fmul_m(k);
            self.air_resistance().write(v.to_f32());
        } else {
            self.air_resistance().write(f32::from_bits(rd::<u32>(h, 0x10)));
        }
        self.physical_flags().update(|f| f | PhysicalFlags::SUBMERGED_IN_WATER | PhysicalFlags::TOUCHING_WATER);
        let b5ac = rd::<u8>(self.ptr(), 0x5AC) | 7;
        for off in [0x494, 0x49C, 0x4A0, 0x58C] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.current_field().write(0);
        self.prev_volume().write(f32::from_bits(0x40E0_0000));
        self.time_of_last_particle().write(0);
        wr::<u8>(self.ptr(), 0x5AC, b5ac);
        self.locked_heading().write(f32::from_bits(0xC61C_3FF6));
        self.blow_up_timer().write(0.0);
        self.entity_that_set_us_on_fire().write(None);
        self.num_wake_coords().write(0);
        for i in 0..0x20 {
            self.wake_pt_counters().at(i as usize).write(0.0);
        }
        self.ammo_in_clip().write(0x14);
        self.boat_door().axis().write(2);
        if self.model_index().read() == 0x1E4 {
            self.boat_door().open_angle().write(f32::from_bits(0x3EA0_D97C));
            self.boat_door().closed_angle().write(f32::from_bits(0xBEA0_D97C));
            self.boat_door().dirn().write(4);
        } else {
            self.boat_door().open_angle().write(f32::from_bits(0x3F20_D97C));
            self.boat_door().closed_angle().write(f32::from_bits(0xBF20_D97C));
            self.boat_door().dirn().write(3);
        }
        audio_initialise(self.ptr().byte_add(0x138), self.into());
        self.fx_sys_prop().at(1).write(GPtr::NULL);
        self.fx_sys_prop().at(0).write(GPtr::NULL);
        self
    }
}

use sa_world::world::common::entity_pos as pos_of;
use sa_core::timer::TIME_MS;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::world::common::CAM_ENTITY;

/// A boat (`+0x590 == 5`) with wake points whose offset from the camera (x stored as f32, y at
/// register precision) has a dot product with the normalised 2D camera front (left unnormalised
/// when its length is not `> 0`) in [[0x866D14], [0x858628]] and a squared distance (from the f32
/// offsets, stored as f32) not above [0x859AEC] is appended while there is room; otherwise the list
/// entry with the smallest squared distance to the camera (`< 999999.9`, stored as f32) is replaced
/// when this boat's distance is smaller or the boat is player-controlled (status 0). (gta-reversed
/// replaces the farthest entry; the bytes keep the minimum.)
#[hook(addr = 0x6F2710, conv = cdecl, name = "CBoat::FillBoatList", expect = "83 EC 1C 33 C0")]
pub fn fill_boat_list() {
    let list = FRAME_WAKE_GENERATING_BOATS.ptr().cast::<GPtr<u8>>();
    FRAME_WAKE_GENERATING_BOATS.set([GPtr::NULL; 4]);
    let cm = CAM_ENTITY.get();
    let cpos = if cm.is_null() {
        GPtr::<u8>::from_addr(0xB6F02C)
    } else {
        cm.byte_add(0x30)
    };
    let (cx, cy) = (rd::<f32>(cpos, 0), rd::<f32>(cpos, 4));
    let fx = x(g::<f32>(0xB6F9AC).read());
    let fy = x(g::<f32>(0xB6F9B0).read());
    let len = fy.fmul(fy).fadd(fx.fmul(fx)).fsqrt();
    let (dx, dy) = if crate::common::jne_mask(len, x(ZERO.get()), 0x41) {
        (fx, fy)
    } else {
        let inv = len.fdivr_m(ONE.get());
        (fx.fmul(inv), fy.fmul(inv))
    };
    let pool = g::<GPtr<u8>>(0xB74494).read();
    let mut i = rd::<i32>(pool, 8);
    let mut count: i16 = 0;
    while i != 0 {
        i -= 1;
        let pool = g::<GPtr<u8>>(0xB74494).read();
        if rd::<u8>(rd::<GPtr<u8>>(pool, 4), i as isize) & 0x80 != 0 {
            continue;
        }
        let v = rd::<GPtr<u8>>(pool, 0).byte_add(i as isize * 0xA18);
        if v.is_null() || rd::<u32>(v, 0x590) != 5 || rd::<u16>(v, 0x644) == 0 {
            continue;
        }
        let p = pos_of(v);
        let ddx = x(rd::<f32>(p, 0)).fsub_m(cx).to_f32();
        let ddy = x(rd::<f32>(pos_of(v), 4)).fsub_m(cy);
        let ddy_f = ddy.to_f32();
        let dot = ddy.fmul(dy).fadd(x(ddx).fmul(dx));
        if !dot.fcom(x(HUNDRED.get())).test_any(0x41) {
            continue;
        }
        if !crate::common::jp5(dot, x(MINUS_FIFTEEN.get())) {
            continue;
        }
        let d2 = x(ddy_f).fmul_m(ddy_f).fadd(x(ddx).fmul_m(ddx)).to_f32();
        if !x(d2).fcom(x(SIX_THOUSAND_FOUR_HUNDRED.get())).test_any(0x41) {
            continue;
        }
        if count < 4 {
            list.wrapping_index(i32::from(count)).write(v);
            count += 1;
            continue;
        }
        let mut best_i: i16 = -1;
        let mut best = f32::from_bits(0x4974_23FE);
        for k in 0..4i16 {
            let e = pos_of(list.wrapping_index(i32::from(k)).read());
            let ex = x(rd::<f32>(e, 0)).fsub_m(cx);
            let ey = x(rd::<f32>(e, 4)).fsub_m(cy);
            let sum = ey.fmul(ey).fadd(ex.fmul(ex));
            if !crate::common::jp5(sum, x(best)) {
                best = sum.to_f32();
                best_i = k;
            }
        }
        if best_i != -1 && (!crate::common::jp5(x(d2), x(best)) || rd::<u8>(v, 0x36) & 0xF8 == 0) {
            list.wrapping_index(i32::from(best_i)).write(v);
        }
    }
}

/// (clears the sign bit, of a NaN too).
fn fabs(v: sa_math::x87::X87) -> sa_math::x87::X87 {
    sa_math::x87::X87::from_f64_exact(f64::from_bits(v.to_f64().to_bits() & !(1 << 63)))
}

#[hook]
impl Boat {
    /// Brake `+0x4A0` eases toward `GetBrake / 255` (`* [0x858B1C]`), stored, then clamped to [0,
    /// 1] (NaN -> 0) and stored again; below [0x858C28] it is zeroed and the gas `+0x49C` =
    /// `GetAccelerate / 255`, else gas = brake * [0x858EE4]. Steering `+0x58C`: with mouse steering
    /// (0xB6EC2E and 0xC1CC02) the mouse x (0xB73424, when non-zero or while the stick is idle in
    /// mouse mode) adds `* [0x872190]` unless pad `+0x2C`, mode 0xC1CC04 = 2, and `*=
    /// pow([0x872198], timeStep)` when small or pad `+0x2C`; otherwise `+= ((-stick * [0x858B88]) -
    /// s) * [0x87218C] * timeStep`, mode 0.
    #[hook(addr = 0x6F0A10, conv = thiscall, name = "CBoat::ProcessControlInputs", expect = "51 8A 44 24 08", this = "CBoat")]
    pub fn process_control_inputs(self, pad: u32) {
        let k = |a: usize| g::<f32>(a).read();
        let pn = pad as u8;
        self.pad_num().write(pn);
        if pn > 3 {
            self.pad_num().write(3);
        }
        let pn = i32::from(pn);
        let br = crate::common::xi(i32::from(pad_get_brake(get_pad((pn as u32) as i32)) as i16));
        let v = br
            .fmul_m(k(0x859A3C))
            .fsub_m(self.brake_pedal().read())
            .fmul_m(k(0x858B1C))
            .fadd_m(self.brake_pedal().read());
        self.brake_pedal().write(v.to_f32());
        let zero = x(k(0x858B50));
        let v = if !crate::common::jne_mask(v, zero, 0x41) && !jp5(v, x(k(0x858624))) {
            v
        } else if !crate::common::jne_mask(v, zero, 0x41) {
            if jp5(v, x(k(0x858624))) { x(k(0x858624)) } else { v }
        } else {
            zero
        };
        self.brake_pedal().write(v.to_f32());
        if !jp5(v, x(k(0x858C28))) {
            self.brake_pedal().write(0.0);
            let acc = crate::common::xi(i32::from(pad_get_accelerate(get_pad((pn as u32) as i32)) as i16));
            self.gas_pedal().write(acc.fmul_m(k(0x859A3C)).to_f32());
        } else {
            self.gas_pedal().write(v.fmul_m(k(0x858EE4)).to_f32());
        }

        let mode = g::<u32>(0xC1CC04);
        // None: skip the steering update; Some(true): mouse path; Some(false): stick path
        let path: Option<bool> = if USE_MOUSE_3RD_PERSON.get() != 0 && g::<u8>(0xC1CC02).read() != 0 {
            get_pad((pn as u32) as i32);
            // mouse x non-zero, or the stick idle in mouse mode while still steering
            if x(k(0xB73424)).fcom(zero).test_parity(0x44)
                || (!crate::common::jne_mask(fabs(x(self.raw_steer_angle().read())), zero, 0x41)
                    && mode.read() == 2
                    && pad_get_steering_left_right(get_pad((pn as u32) as i32)) == 0)
            {
                Some(true)
            } else if pad_get_steering_left_right(get_pad((pn as u32) as i32)) == 0 && mode.read() == 2 {
                None
            } else {
                Some(false)
            }
        } else {
            Some(false)
        };
        match path {
            Some(true) => {
                if rd::<u16>(get_pad((pn as u32) as i32), 0x2C) == 0 {
                    get_pad((pn as u32) as i32);
                    let s = x(k(0xB73424)).fmul_m(k(0x872190)).fadd_m(self.raw_steer_angle().read());
                    self.raw_steer_angle().write(s.to_f32());
                }
                mode.write(2);
                if !jp5(fabs(x(self.raw_steer_angle().read())), x(k(0x872194))) || rd::<u16>(get_pad((pn as u32) as i32), 0x2C) != 0 {
                    let p = sa_math::x87::X87::from_f64_exact(sa_core::orig::x87_binary(
                        0x822130,
                        x(k(0x872198)).to_f64(),
                        x(k(0xB7CB5C)).to_f64(),
                    ));
                    self.raw_steer_angle().write(p.fmul_m(self.raw_steer_angle().read()).to_f32());
                }
            }
            Some(false) => {
                let ts = k(0xB7CB5C);
                let st = -i32::from(pad_get_steering_left_right(get_pad((pn as u32) as i32)));
                let s = crate::common::xi(st)
                    .fmul_m(k(0x858B88))
                    .fsub_m(self.raw_steer_angle().read())
                    .fmul_m(k(0x87218C))
                    .fmul_m(ts)
                    .fadd_m(self.raw_steer_angle().read());
                self.raw_steer_angle().write(s.to_f32());
                mode.write(0);
            }
            None => {}
        }
        let s = self.raw_steer_angle().read();
        let one = x(k(0x858624));
        let v = if !jp5(one, x(s)) {
            one
        } else if crate::common::jne_mask(x(k(0x858C1C)), x(s), 0x41) {
            x(s)
        } else {
            x(k(0x858C1C))
        };
        self.raw_steer_angle().write(v.to_f32());
        let q = if v.fcom(zero).test_any(1) {
            v.fmul(v).fchs()
        } else {
            v.fmul(v)
        };
        let h = Vehicle::from(self).handling_data().read();
        let r = x(rd::<f32>(h, 0xA0)).fmul_m(k(0x8595EC)).fmul(q);
        self.steer_angle().write(r.to_f32());
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_BOAT_PROCESS_CONTROL_INPUTS,
    HOOK_FILL_BOAT_LIST,
    HOOK_BOAT_CONSTRUCTOR,
    HOOK_BOAT_DESTRUCTOR,
    HOOK_BOAT_SCALAR_DELETING_DTOR,
    HOOK_BOAT_ADD_WAKE_POINT,
];
