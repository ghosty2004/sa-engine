//! `CAutomobile::PreRender`, the per-frame visual update of a
//! four-wheeled vehicle (wheel suspension display, wheel particles, rain splashes, exhaust,
//! emergency / taxi lights, lights and shadow, wheel rotation and matrices, doors, panels and the
//! special moving parts of some models). Ported from the 1.0 US bytes (gta-reversed has no body).
//! `CAutomobile::DoHoverSuspensionRatios` (0x6A45C0).

use crate::views::{HandlingData, HandlingModelFlags};
use crate::rdata::{MINUS_ONE_OVER_10000, ONE_OVER_5000, THREE_FIVE_THOUSANDTHS, ONE_FIFTIETH_871054};
use sa_core::rdata::{HALF, MINUS_ONE, ONE, ONE_HUNDRED_FIFTY, ONE_AND_A_HALF, PI, TEN, THREE_QUARTERS, ZERO, ONE_HUNDREDTH, ONE_TENTH};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::Automobile;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::find_player_vehicle;

use crate::common::{ftol32, g, rd, wr, x, xi};

use crate::bindings::add_damaged_vehicle_particles;
use crate::bindings::add_exhaust_particles;
use crate::bindings::add_single_wheel_particles;
use crate::bindings::do_vehicle_lights;
use crate::bindings::door_process;
use sa_world::bindings::get_wheel_status;
use crate::bindings::process_wheel_rotation;
use sa_world::bindings::register_corona;
use crate::bindings::store_shadow_for_vehicle;
use sa_core::bindings::matrix_attach;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_rotate_x;
use sa_core::bindings::matrix_set_rotate;
use sa_core::bindings::matrix_update_rw;
use sa_stream::bindings::get_wheel_posn;
use sa_world::bindings::add_light;
use sa_world::bindings::cam_no_rain;
use sa_world::bindings::player_no_rain;
use crate::bindings::set_component_rotation;
use crate::bindings::update_wheel_matrix;
use crate::bindings::vehicle_pre_render;
use sa_core::bindings::matrix_mul_vec as matrix_mul_vector;
use sa_core::bindings::matrix_set_translate_only;
use sa_stream::bindings::get_frame_from_id;
use sa_world::bindings::entity_get_col_model as get_col_model;
use crate::bindings::get_vehicle_appearance;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::get_water_level;
use sa_world::bindings::placeable_get_top_direction as get_top_direction;
use sa_world::bindings::physical_get_speed as get_speed;
use sa_world::bindings::{fx_add_particle, fx_prt_mult_ctor, get_triangle_point};
use crate::common::{f32_of, rand_at};
use crate::mvpd_v1::read_vec;
use sa_core::field::ptr_of as vp;
use crate::globals::HOIST_DOWN_LIMIT;
use sa_world::globals::SPRITE_BRIGHTNESS;
use sa_core::shared_globals::RAIN;
use crate::globals::DEFAULT_COLLISION_EXTENDLIMIT;
orig! {
    pub(crate) fn get_looking_forward_first_person(cam: GPtr<u8>) -> u8 = thiscall 0x50AED0 => unported;
    fn process_swinging_door(v: GPtr<u8>, node: i32, door: i32) = thiscall 0x6A9D70 => crate::views::Automobile::process_swinging_door_port;
    pub(crate) fn process_panel(p: GPtr<u8>, v: GPtr<u8>, frame: GPtr<u8>, mx: u32, my: u32, mz: u32, tx: u32, ty: u32, tz: u32, ret: u32, damp: u32) = thiscall 0x6F49A0 => unported;
    pub(crate) fn set_transmission_rotation(v: GPtr<u8>, frame: GPtr<u8>, l: f32, r: f32, wx: f32, wy: f32, wz: f32, front: u32) = thiscall 0x6DBBB0 => unported;
    fn v_do_hover_suspension_ratios(v: GPtr<u8>) = thiscall vslot 0x114 => unported;
    fn v_do_burst_and_soft_ground_ratios(v: GPtr<u8>) = thiscall vslot 0xD0 => unported;
    fn v_get_tow_hitch_pos(v: GPtr<u8>, out: GPtr<u8>, b: u32, other: GPtr<u8>) -> u8 = thiscall vslot 0xEC => unported;
    fn v_get_tow_bar_pos(v: GPtr<u8>, out: GPtr<u8>, b: u32, other: GPtr<u8>) -> u8 = thiscall vslot 0xF0 => unported;
}

const F1: u32 = 0x3F80_0000;
fn corona_range() -> u32 {
    x(LOD_DIST_MULTIPLIER.get()).fmul_m(ONE_HUNDRED_FIFTY.get()).to_f32().to_bits()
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

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

use sa_world::world::common::entity_pos as pos_ptr;
use sa_core::rdata::MINUS_TWO;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::timer::TIME_MS;
use sa_stream::modelinfo::atomic::LOD_DIST_MULTIPLIER;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_core::timer::TIME_STEP;
use crate::views::AutomobileFlags;
use sa_core::game::CURR_AREA;

fn frame(this: GPtr<u8>, node: isize) -> GPtr<u8> {
    let automobile = Automobile::from(this);
    GPtr::<u8>::from(automobile.car_nodes().at(node as usize).read())
}

/// A stack `CMatrix` (0x48 bytes) as the original builds it inline: attach matrix (+0x40) and the
/// owns flag (+0x44) zero, the rest written by `Attach`.
struct StackMatrix([u32; 0x12]);

impl StackMatrix {
    fn new() -> StackMatrix {
        StackMatrix([0; 0x12])
    }
    fn ptr(&mut self) -> GPtr<u8> {
        GPtr::from_raw(self.0.as_mut_ptr()).cast()
    }
}

#[hook]
impl Automobile {
    /// ; with the cars-on-water cheat the virtual hover suspension ratios. (`lineStart.z - q *
    /// spring` with `q = (c - r) / (1 - r)`, `r = 1 - spring / line`; set directly when the wheel
    /// touches and the value rises, else eased by 0.75).
    ///
    /// The light-bar and taxi corona colour dwords carry stack residue above their byte in the
    /// original (passed zero-extended here).
    #[hook(addr = 0x6aab50, conv = thiscall, name = "CAutomobile::PreRender", this = "CAutomobile",
           expect = "6A FF 90 E9 34 E1 D5 FF",
           route = "L2", hazards = "x87-transcendental,uninit-locals",
           recs = "driving,car-ai,grove-walk",
           note = "entry `push -1; nop; jmp 0x408c8c` (SEH setup in a protection fragment) and the light-bar timer read through the fragment 0x401740 (CTimer::m_snTimeInMilliseconds); fsin/fcos/fpatan via X87, _CIasin/_CIpow via orig; stack CMatrix locals zeroed")]
    pub fn pre_render(self) {
        vehicle_pre_render(self.into());
        if g::<u8>(0x96_9152).read() != 0 {
            v_do_hover_suspension_ratios(self.into());
        }
        // L124: the collision data
        let col_data = rd::<GPtr<u8>>(get_col_model(self.into()), 0x2C);
        if self.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) && (self.sub_kind().read().into_raw() as u32) != 1 {
            v_do_burst_and_soft_ground_ratios(self.into());
            for i in 0..4isize {
                let r = ld(self.into(), 0x878 + 4 * i)
                    .fdiv_m(self.suspension_line_length().at(i as usize).read())
                    .fsubr_m(ONE.get());
                let q = ld(self.into(), 0x7D4 + 4 * i).fsub(r).fdiv(c(F1).fsub(r)).to_f32();
                let lines = rd::<GPtr<u8>>(col_data, 0x10);
                let mut v = ld(lines, 0x20 * i + 8);
                if !le(x(q), X87::zero()) {
                    v = v.fsub(x(q).fmul_m(self.suspension_spring_length().at(i as usize).read()));
                }
                let cur = 0x838 + 4 * i;
                let direct = !ge(ld(self.into(), 0x7D4 + 4 * i), c(F1)) && !v.fcom(ld(self.into(), cur)).test_any(0x41);
                if !direct {
                    v = v
                        .fsub_m(rd::<f32>(self.ptr(), cur))
                        .fmul_m(THREE_QUARTERS.get())
                        .fadd_m(rd::<f32>(self.ptr(), cur));
                }
                wr::<f32>(self.ptr(), cur, v.to_f32());
            }
        }
        let m: MatrixLink = self.matrix().get();
        // L144: forward speed scaled, L154: speed
        let fwd_speed = ld(self.into(), 0x4C)
            .fmul_m(m.forward().z().read())
            .fadd(ld(self.into(), 0x48).fmul_m(m.forward().y().read()))
            .fadd(ld(self.into(), 0x44).fmul_m(m.forward().x().read()))
            .fdiv_m(g::<f32>(0xC1_BFF0).read())
            .to_f32();
        let (vx, vy, vz) = (ld(self.into(), 0x44), ld(self.into(), 0x48), ld(self.into(), 0x4C));
        let speed = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt().to_f32();
        let model = self.model_index().read();
        if model != 0xFFFE && model != 0x21B && model != 0x1B9 {
            if self.info().status().get() == 2 {
                simple_wheel_contacts(self);
            }
            let st = self.info().status().get();
            if st <= 3 {
                wheel_particles(self.into(), speed);
            }
        }
        if self.car_nodes().at(3).is_some() {
            middle_wheel_particles(self, speed);
        }
        if cam_no_rain() == 0
            && player_no_rain() == 0
            && !ge(x(fwd_speed).fabs(), c(0x41A0_0000))
            && !le(x(RAIN.get()), c(0x3CA3_D70A))
            && (CURR_AREA.get() as u32) == 0
        {
            add_water_splash_particles(self.into());
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON)
            && !HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::NO_EXHAUST)
            && !ge(x(fwd_speed), c(0x4302_0000))
            && !self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING)
            && !self.vehicle_flags2().byte_intersects(VehicleFlags2::DISABLE_PARTICLES)
        {
            add_exhaust_particles(self.into());
        }
        add_damaged_vehicle_particles(self.into());
        model_lights(self, model);

        let model = self.model_index().read();
        if model != 0x1B9
            && model != 0xFFFE
            && model != 0x1B0
            && !self.vehicle_flags2().byte_intersects(VehicleFlags2::IS_RC_VEHICLE)
            && get_vehicle_appearance(self.into()) != 3
        {
            let model = self.model_index().read();
            let flags = if model == 0x214 || model == 0x1D7 { 0 } else { 3 };
            do_vehicle_lights(self.into(), GPtr::<u8>::from(self.matrix().read()), flags);
        }
        if !(find_player_vehicle(-1, 0) == self.ptr()
            && get_looking_forward_first_person(GPtr::from_addr(0xB6_F028)) != 0)
        {
            let k = if self.vehicle_flags2().byte_intersects(VehicleFlags2::IS_RC_VEHICLE) && (self.sub_kind().read().into_raw() as u32) != 0 {
                4
            } else {
                0
            };
            store_shadow_for_vehicle(self.into(), k);
        }

        // L100: the stack matrix (inline constructor: attach / owns zero)
        let mut l100 = StackMatrix::new();
        let mi = crate::common::model_info(i32::from(self.model_index().read() as i16));
        if self.model_index().read() == 0x1B0 {
            set_component_rotation(self.into(), frame(self.into(), 0x10), 2, self.doom_vertical_rotation().read(), 1);
        }
        wheels(self, mi);
        let edi = if self.model_index().read() == 0x1B0 { 7 } else { 0 };
        for node in [2, 5, 4, 7] {
            update_wheel_matrix(self.into(), node, edi);
        }
        if self.car_nodes().at(3).is_some() {
            update_wheel_matrix(self.into(), 3, edi);
        }
        if self.car_nodes().at(6).is_some() {
            update_wheel_matrix(self.into(), 6, edi);
        }
        if self.model_index().read() != 0x1B0 {
            doors_and_panels(self, &mut l100);
        }
        // the speeds of self frame for the next frame's panels and doors
        let vz = ld(self.into(), 0x4C).fadd_m(self.friction_move_speed().z().read());
        let vy = ld(self.into(), 0x48).fadd_m(self.friction_move_speed().y().read());
        let vx = ld(self.into(), 0x44).fadd_m(self.friction_move_speed().x().read());
        self.move_force().x().write(vx.to_f32());
        self.move_force().y().write(vy.to_f32());
        self.move_force().z().write(vz.to_f32());
        let tz = ld(self.into(), 0x58).fadd_m(self.friction_turn_speed().z().read());
        let ty = ld(self.into(), 0x54).fadd_m(self.friction_turn_speed().y().read());
        let tx = ld(self.into(), 0x50).fadd_m(self.friction_turn_speed().x().read());
        self.turn_force().x().write(tx.to_f32());
        self.turn_force().y().write(ty.to_f32());
        self.turn_force().z().write(tz.to_f32());
        model_specials(self.into(), mi, col_data, &mut l100);
        let model = self.model_index().read();
        let f = self.handling_flags_int_value().read() as u32;
        if model == 0x1EF || (f & 0x1_0000 != 0 && f & 0x2_0000 != 0 && (self.sub_kind().read().into_raw() as u32) == 0) {
            let mut p = CVector::default();
            let pp = GPtr::from_raw(&mut p).cast::<u8>();
            get_wheel_posn(mi, 0, pp, 0);
            set_transmission_rotation(
                self.into(),
                frame(self.into(), 0x14),
                self.wheel_position().at(0).read(),
                self.wheel_position().at(2).read(),
                p.x,
                p.y,
                p.z,
                1,
            );
            get_wheel_posn(mi, 1, pp, 0);
            let p = rv(pp, 0);
            set_transmission_rotation(
                self.into(),
                frame(self.into(), 0x15),
                self.wheel_position().at(1).read(),
                self.wheel_position().at(3).read(),
                p.x,
                p.y,
                p.z,
                0,
            );
        }
        matrix_dtor(l100.ptr());
    }
}

fn simple_wheel_contacts(this: Automobile) {
    // L84: the stack matrix of this block
    let mut l84 = StackMatrix::new();
    for (node, comp, out, surf) in [
        (4isize, 0x844isize, 0x7A8isize, 0x7CBisize),
        (7, 0x83C, 0x750, 0x773),
        (2, 0x840, 0x77C, 0x79F),
        (5, 0x838, 0x724, 0x747),
    ] {
        matrix_attach(l84.ptr(), frame(this.into(), node).byte_add(0x10), 0);
        let mp = l84.ptr();
        let mut local = CVector::new(
            rd::<f32>(mp, 0x30),
            rd::<f32>(mp, 0x34),
            ld(this.into(), comp).fmul_m(ONE_AND_A_HALF.get()).to_f32(),
        );
        let mut o = CVector::default();
        let r = matrix_mul_vector(
            GPtr::from_raw(&mut o).cast(),
            this.matrix().get().ptr(),
            GPtr::from_raw(&mut local).cast(),
        );
        let v = rv(r, 0);
        wr::<f32>(this.ptr(), out, v.x);
        wr::<f32>(this.ptr(), out + 4, v.y);
        wr::<f32>(this.ptr(), out + 8, v.z);
        wr::<u8>(this.ptr(), surf, 0);
    }
    matrix_dtor(l84.ptr());
}

fn wheel_particles(this: GPtr<u8>, speed: f32) {
    let automobile = Automobile::from(this);
    let spinning = automobile.wheel_states().at(1).read() as u32 == 2 || automobile.wheel_states().at(3).read() as u32 == 2;
    for i in 0..4i32 {
        let ii = i as isize;
        let mut flags = if (i == 0 || i == 2) && !spinning { 4 } else { 0 };
        if rd::<u8>(this, 0x820 + ii) != 0 {
            flags += 1;
        }
        if rd::<u8>(this, 0x824 + ii) != 0 {
            flags += 2;
        }
        let side = if i == 0 || i == 1 { 0xBF80_0000u32 } else { F1 };
        let cp = this.byte_add(0x724 + 0x2C * ii);
        let status = get_wheel_status(this.byte_add(0x5A0), i as u32);
        add_single_wheel_particles(
            this,
            automobile.wheel_states().at(ii as usize).read() as u32,
            status,
            automobile.wheels_suspension_compression_prev().at(ii as usize).read(),
            speed,
            cp,
            cp,
            side as i32,
            i,
            automobile.wheel_skidmark_type().at(ii as usize).read() as u32,
            this.byte_add(0x820 + ii),
            flags,
        );
    }
}

fn middle_wheel_particles(this: Automobile, speed: f32) {
    for (blood, b2, cp_off, state, wheel, comp, skid, id) in [
        (
            0x821isize, 0x825isize, 0x750isize, 0x96Cisize, 1i32, 0x7E8isize, 0x814isize, 5i32,
        ),
        (0x823, 0x827, 0x7A8, 0x974, 3, 0x7F0, 0x81C, 6),
    ] {
        let mut flags = u32::from(rd::<u8>(this.ptr(), blood) != 0);
        if rd::<u8>(this.ptr(), b2) != 0 {
            flags += 2;
        }
        let m = this.matrix().get();
        let fz = ld(m.into(), 0x18).fadd(ld(m.into(), 0x18));
        let fy = ld(m.into(), 0x14).fadd(ld(m.into(), 0x14)).to_f32();
        let fx = ld(m.into(), 0x10).fadd(ld(m.into(), 0x10)).to_f32();
        let cp = this.ptr().byte_add(cp_off);
        let mut from = CVector::new(
            x(fx).fadd_m(rd::<f32>(cp, 0)).to_f32(),
            x(fy).fadd_m(rd::<f32>(cp, 4)).to_f32(),
            fz.fadd_m(rd::<f32>(cp, 8)).to_f32(),
        );
        let status = get_wheel_status(this.ptr().byte_add(0x5A0), wheel as u32);
        add_single_wheel_particles(
            this.into(),
            rd::<u32>(this.ptr(), state),
            status,
            rd::<f32>(this.ptr(), comp),
            speed,
            cp,
            GPtr::from_raw(&mut from).cast(),
            F1 as i32,
            id,
            rd::<u32>(this.ptr(), skid),
            this.ptr().byte_add(blood),
            flags,
        );
    }
}

fn model_lights(this: Automobile, model: u16) {
    let k = model.wrapping_sub(0x197);
    if k > 0xC0 {
        return;
    }
    match model {
        0x197 | 0x1A0 | 0x1AB | 0x254 | 0x255 | 0x256 | 0x257 => {
            if !this.vehicle_flags2().byte_intersects(VehicleFlags2::SIREN_OR_ALARM) {
                return;
            }
            light_bar(this, model);
        }
        0x1A4 | 0x1B6 => {
            if !this.automobile_flags().byte_intersects(AutomobileFlags::TAXI_LIGHT) {
                return;
            }
            let (ly, lz) = if model == 0x1A4 {
                (0xBECC_CCCDu32, 0x3F73_3333u32)
            } else {
                (0, 0x3F59_999A)
            };
            let mut local = CVector::new(0.0, f32::from_bits(ly), f32::from_bits(lz));
            let lp = GPtr::from_raw(&mut local).cast::<u8>();
            let mut w = CVector::default();
            let wp = matrix_mul_vector(GPtr::from_raw(&mut w).cast(), this.matrix().get().ptr(), lp);
            let world = rv(wp, 0);
            let b = ftol32(x(SPRITE_BRIGHTNESS.get()).fmul_m(TEN.get())) as u32;
            register_corona(
                (this.ptr().addr() as u32).wrapping_add(0x11),
                this.into(),
                b,
                b,
                0,
                0xFF,
                lp,
                f32::from_bits(0x3F4C_CCCD).to_bits(),
                f32::from_bits(corona_range()).to_bits(),
                1,
                0,
                1,
                0,
                0,
                f32::from_bits(0).to_bits(),
                0,
                f32::from_bits(0x3FC0_0000).to_bits(),
                0,
                f32::from_bits(0x4170_0000).to_bits(),
                0,
                1,
            );
            add_light(
                0,
                f32::from_bits(world.x.to_bits()),
                f32::from_bits(world.y.to_bits()),
                f32::from_bits(world.z.to_bits()),
                f32::from_bits(0),
                f32::from_bits(0),
                f32::from_bits(0),
                f32::from_bits(0x4120_0000),
                f32::from_bits(0x3DCC_CCCD),
                f32::from_bits(0x3DCC_CCCD),
                f32::from_bits(0x3D4C_CCCD),
                0,
                1,
                GPtr::NULL,
            );
        }
        0x1EA => {
            if !this.vehicle_flags2().byte_intersects(VehicleFlags2::SIREN_OR_ALARM) {
                return;
            }
            let mut local = CVector::new(0.0, f32::from_bits(0x3F99_999A), 0.5);
            if TIME_MS.get() & 0x100 == 0 {
                return;
            }
            let m = this.matrix().get();
            let mut top = [0f32; 3];
            let t =
                get_top_direction(GPtr::from_addr(0xB6_F028), GPtr::from_raw(top.as_mut_ptr())).cast::<u8>();
            let d = ld(m.into(), 0x18)
                .fmul_m(rd::<f32>(t, 8))
                .fadd(ld(m.into(), 0x14).fmul_m(rd::<f32>(t, 4)))
                .fadd(ld(m.into(), 0x10).fmul_m(rd::<f32>(t, 0)));
            if ge(d, X87::zero()) {
                return;
            }
            register_corona(
                (this.ptr().addr() as u32).wrapping_add(0x15),
                this.into(),
                0,
                0,
                0xFF,
                0xFF,
                GPtr::from_raw(&mut local).cast(),
                f32::from_bits(0x3ECC_CCCD).to_bits(),
                f32::from_bits(corona_range()).to_bits(),
                0,
                0,
                0,
                0,
                0,
                f32::from_bits(0).to_bits(),
                0,
                f32::from_bits(0x3FC0_0000).to_bits(),
                0,
                f32::from_bits(0x4170_0000).to_bits(),
                0,
                1,
            );
        }
        _ => {}
    }
}

fn light_bar(this: Automobile, model: u16) {
    // p1 (L150..), p2 (L140..) and the four colour bytes L144, L15c, L154, L158
    let (p1, p2, c144, c15c, c154, c158) = match model {
        0x257 => (
            [0x3F33_3333u32, 0xBDCC_CCCD, 0x3F99_999A],
            [0xBF33_3333u32, 0xBDCC_CCCD, 0x3F99_999A],
            0xFFu8,
            0u8,
            0u8,
            0xFFu8,
        ),
        0x254..=0x256 => (
            [0x3F33_3333, 0xBECC_CCCD, F1],
            [0xBF33_3333, 0xBECC_CCCD, F1],
            0xFF,
            0,
            0,
            0xFF,
        ),
        0x1AB => (
            [0x3F0C_CCCD, 0x3F8C_CCCD, 0x3FB3_3333],
            [0xBF0C_CCCD, 0x3F8C_CCCD, 0x3FB3_3333],
            0xFF,
            0,
            0,
            0xFF,
        ),
        0x1A0 => (
            [0x3F19_999A, 0x3F66_6666, 0x3F99_999A],
            [0xBF19_999A, 0x3F66_6666, 0x3F99_999A],
            0xFF,
            0xFF,
            0xFF,
            0xFF,
        ),
        _ => (
            [0x3F66_6666, 0x404C_CCCD, 0x3FA6_6666],
            [0xBF66_6666, 0x404C_CCCD, 0x3FA6_6666],
            0xFF,
            0xFF,
            0xFF,
            0,
        ),
    };
    let fv = |b: u32| f32::from_bits(b);
    // registers al = c144, cl = c158, dl = c15c
    let time = TIME_MS.get();
    let mut edi = time & 0x3FF;
    let div6 = |v: u8| (i32::from(v) / 6) as u8;
    let (mut bl, mut c181, mut c175) = if edi < 0x200 {
        (div6(c144), 0u8, 0u8)
    } else {
        (div6(c15c), div6(c154), div6(c158))
    };
    edi &= 0x1FF;
    let scale = |v: u8, f: X87| ftol32(xi(i32::from(v)).fmul(f).fmul_m(ONE_HUNDREDTH.get())) as u8;
    if edi < 0x64 {
        let f = xi(edi as i32);
        bl = scale(bl, f);
        c181 = scale(c181, f);
        c175 = scale(c175, f);
    } else if edi > 0x19C {
        let f = xi((0x200 - edi) as i32);
        bl = scale(bl, f);
        c181 = scale(c181, f);
        c175 = scale(c175, f);
    }
    let m = this.matrix().get();
    let p = pos_ptr(this.into());
    let (px, py, pz) = (rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8));
    let uy2 = ld(m.into(), 0x24).fadd(ld(m.into(), 0x24)).to_f32();
    let ux2 = ld(m.into(), 0x20).fadd(ld(m.into(), 0x20)).to_f32();
    let uz2 = ld(m.into(), 0x28).fadd(ld(m.into(), 0x28));
    let lz = uz2.fadd_m(pz).to_f32();
    let ly = x(py).fadd_m(uy2).to_f32();
    let lx = x(px).fadd_m(ux2).to_f32();
    let k005 = f32::from_bits(0x3BA3_D70A);
    add_light(
        0,
        f32::from_bits(lx.to_bits()),
        f32::from_bits(ly.to_bits()),
        f32::from_bits(lz.to_bits()),
        f32::from_bits(0),
        f32::from_bits(0),
        f32::from_bits(0),
        f32::from_bits(0x4120_0000),
        f32::from_bits(xi(i32::from(bl)).fmul_m(k005).to_f32().to_bits()),
        f32::from_bits(xi(i32::from(c181)).fmul_m(k005).to_f32().to_bits()),
        f32::from_bits(xi(i32::from(c175)).fmul_m(k005).to_f32().to_bits()),
        0,
        1,
        GPtr::NULL,
    );
    let gb = SPRITE_BRIGHTNESS.get();
    let br = |v: u8| ftol32(xi(i32::from(v)).fmul_m(gb).fmul_m(ONE_TENTH.get())) as u8;
    let r144 = br(c144);
    let zero = ftol32(x(gb).fmul_m(ZERO.get())) as u8;
    let r15c = br(c15c);
    let r154 = br(c154);
    let r158 = br(c158);
    let third = f32::from_bits(0x3EAA_AAAB);
    for i in 0..4u32 {
        let fi = xi(i as i32);
        let t = c(0x4040_0000).fsub(fi);
        let phase = (time.wrapping_add(0x40 * i) >> 8) & 3;
        let z = x(fv(p1[2]))
            .fmul(fi)
            .fadd(x(x(fv(p2[2])).fmul(t).to_f32()))
            .to_f32();
        let yv = x(x(fv(p1[1])).fmul(fi).to_f32())
            .fadd(x(x(fv(p2[1])).fmul(t).to_f32()))
            .to_f32();
        let xv = x(x(fv(p1[0])).fmul(fi).to_f32())
            .fadd(t.fmul_m(fv(p2[0])))
            .to_f32();
        let mut lp = CVector::new(
            x(xv).fmul_m(third).to_f32(),
            x(yv).fmul_m(third).to_f32(),
            x(z).fmul_m(third).to_f32(),
        );
        let (r, gg, b) = match phase {
            0 => (r144, zero, zero),
            2 => (r15c, r154, r158),
            _ => continue,
        };
        register_corona(
            (this.ptr().addr() as u32).wrapping_add(0x15 + i),
            this.into(),
            u32::from(r),
            u32::from(gg),
            u32::from(b),
            0xFF,
            GPtr::from_raw(&mut lp).cast(),
            f32::from_bits(0x3ECC_CCCD).to_bits(),
            f32::from_bits(corona_range()).to_bits(),
            0,
            0,
            0,
            0,
            0,
            f32::from_bits(0).to_bits(),
            0,
            f32::from_bits(0x3FC0_0000).to_bits(),
            0,
            f32::from_bits(0x4170_0000).to_bits(),
            0,
            1,
        );
    }
}

fn wheels(this: Automobile, mi: GPtr<u8>) {
    let heli = HandlingData::from(Vehicle::from(this).handling_data().read()).model_flags().read().contains(HandlingModelFlags::IS_HELI);
    let m = this.matrix().get().ptr();
    let steer = ld(this.into(), 0x494);
    let mut d = CVector::new(steer.fsin().fchs().to_f32(), steer.fcos().to_f32(), 0.0);
    // La8: front wheel direction, L118: rear wheel direction
    let mut front = CVector::default();
    multiply3x3(
        GPtr::from_raw(&mut front).cast(),
        m,
        GPtr::from_raw(&mut d).cast(),
    );
    let m = this.matrix().get();
    let mut rear = rv(m.into(), 0x10);
    let f = this.handling_flags_int_value().read() as u32;
    let rear_dir = if f & 0x20 != 0 {
        front = rv(m.into(), 0x10);
        let s = ld(this.into(), 0x494);
        Some((s.fsin().to_f32(), s.fcos().to_f32()))
    } else if f & 0x40 != 0 && ld(this.into(), 0x498).fcom(X87::zero()).test_parity(0x44) {
        let s = ld(this.into(), 0x498);
        Some((s.fsin().fchs().to_f32(), s.fcos().to_f32()))
    } else {
        None
    };
    if let Some((a, b)) = rear_dir {
        let mut d = CVector::new(a, b, 0.0);
        let mut o = CVector::default();
        rear = rv(
            multiply3x3(GPtr::from_raw(&mut o).cast(), m.into(), GPtr::from_raw(&mut d).cast()),
            0,
        );
    }
    for i in 0..4isize {
        if le(ld(this.into(), 0x7F4 + 4 * i), X87::zero()) {
            continue;
        }
        if heli && i != 0 && i != 2 {
            continue;
        }
        let p = pos_ptr(this.into());
        let cp = this.ptr().byte_add(0x724 + 0x2C * i);
        let rel = CVector::new(
            ld(cp, 0).fsub_m(rd::<f32>(p, 0)).to_f32(),
            ld(cp, 4).fsub_m(rd::<f32>(p, 4)).to_f32(),
            ld(cp, 8).fsub_m(rd::<f32>(p, 8)).to_f32(),
        );
        let mut tmp = CVector::default();
        let mut sp = rv(get_speed(this.into(), GPtr::from_raw(&mut tmp), rel).cast(), 0);
        let (radius, dir) = if i == 0 || i == 2 {
            (ld(mi, 0x40).fmul_m(HALF.get()).to_f32(), &mut front)
        } else {
            (ld(mi, 0x44).fmul_m(HALF.get()).to_f32(), &mut rear)
        };
        let w = st0(process_wheel_rotation(
            this.into(),
            this.wheel_states().at(i as usize).read() as u32,
            GPtr::from_raw(dir).cast(),
            GPtr::from_raw(&mut sp).cast(),
            radius,
        ))
        .to_f32();
        this.wheel_speed().at(i as usize).write(w);
        let rot = x(ts()).fmul_m(w).fadd_m(this.wheel_rotation().at(i as usize).read()).to_f32();
        this.wheel_rotation().at(i as usize).write(rot);
    }
}

fn doors_and_panels(this: Automobile, l100: &mut StackMatrix) {
    for (node, door) in [(0xA, 2), (8, 3), (0xB, 4), (9, 5), (0x10, 0), (0x11, 1)] {
        process_swinging_door(this.into(), node, door);
    }
    for k in 0..3isize {
        let pn = this.ptr().byte_add(0x6AC + 0x20 * k);
        let comp = rd::<i16>(pn, 0);
        if comp <= -1 {
            continue;
        }
        let ms = rv(this.into(), 0x8B4);
        let tsp = rv(this.into(), 0x8C0);
        process_panel(
            pn,
            this.into(),
            frame(this.into(), isize::from(comp)),
            ms.x.to_bits(),
            ms.y.to_bits(),
            ms.z.to_bits(),
            tsp.x.to_bits(),
            tsp.y.to_bits(),
            tsp.z.to_bits(),
            0xBF80_0000,
            0xBF80_0000,
        );
    }
    let node = if this.model_index().read() == 0x220 { 0x15 } else { 1 };
    if this.swinging_chassis().door_state().read() != 1 {
        return;
    }
    let fr = frame(this.into(), node);
    if fr.is_null() {
        return;
    }
    matrix_attach(l100.ptr(), fr.byte_add(0x10), 0);
    let mp = l100.ptr();
    // L130: the frame position, L10c: the hinge offset in world axes, L150: the rotation angles
    let mut pos = rv(mp, 0x30);
    let mut off = CVector::default();
    let offp = GPtr::from_raw(&mut off).cast::<u8>();
    let mut ang = [0f32; 3];
    multiply3x3(offp, this.matrix().get().ptr(), GPtr::from_raw(&mut pos).cast());
    door_process(
        this.ptr().byte_add(0x70C),
        this.into(),
        this.ptr().byte_add(0x8B4),
        this.ptr().byte_add(0x8C0),
        offp,
    );
    ang[usize::from(this.swinging_chassis().axis().read())] = this.swinging_chassis().angle().read();
    matrix_set_rotate(mp, ang[0], ang[1], ang[2]);
    if this.model_index().read() == 0x220 {
        let a = xi(i32::from(this.misc_component_angle().read()))
            .fmul_m(MINUS_ONE_OVER_10000.get())
            .to_f32();
        matrix_rotate_x(mp, a);
    }
    wr::<f32>(mp, 0x30, x(pos.x).fadd_m(rd::<f32>(mp, 0x30)).to_f32());
    wr::<f32>(mp, 0x34, x(pos.y).fadd_m(rd::<f32>(mp, 0x34)).to_f32());
    wr::<f32>(mp, 0x38, ld(mp, 0x38).fadd_m(pos.z).to_f32());
    matrix_update_rw(mp);
}

/// The strut tilt the shovel / strut models compute per wheel (stored into the attached matrix at
/// `slot`, then `UpdateRW`).
#[allow(clippy::too_many_arguments)]
fn strut(
    this: Automobile,
    l100: &mut StackMatrix,
    col_data: GPtr<u8>,
    node: isize,
    wheel: isize,
    slot: isize,
    along: isize,
    pos_off: isize,
) {
    let fr = frame(this.into(), node);
    if fr.is_null() {
        return;
    }
    matrix_attach(l100.ptr(), fr.byte_add(0x10), 0);
    let mp = l100.ptr();
    let line = rd::<GPtr<u8>>(col_data, 0x10).byte_add(0x20 * wheel);
    let h = Vehicle::from(this).handling_data().read();
    let den = ld(line, along).fsub_m(rd::<f32>(mp, pos_off));
    let num = ld(line, 8)
        .fsub_m(rd::<f32>(h, 0xB8))
        .fsubr_m(this.wheel_position().at(wheel as usize).read());
    wr::<f32>(mp, slot, num.fdiv(den).to_f32());
    matrix_update_rw(mp);
}

fn model_specials(this: GPtr<u8>, mi: GPtr<u8>, col_data: GPtr<u8>, l100: &mut StackMatrix) {
    let automobile = Automobile::from(this);
    let model = automobile.model_index().read();
    let ts = ts();
    let u86c = || xi(i32::from(automobile.misc_component_angle().read()));
    let gas_rate = |this: GPtr<u8>| {
        let r = if le(ld(this, 0x49C).fabs(), X87::zero()) {
            f32::from_bits(0x3E99_999A)
        } else {
            0.5
        };
        x(ts).fmul_m(r).to_f32()
    };
    match model {
        0x1A8 => {
            let a = gas_rate(this);
            set_component_rotation(this, frame(this, 0x14), 1, a, 0);
            set_component_rotation(this, frame(this, 0x18), 1, x(a).fmul_m(ONE_AND_A_HALF.get()).to_f32(), 0);
            get_col_model(this);
            for (k, node) in [21isize, 0, 22].into_iter().enumerate() {
                if node == 0 {
                    continue;
                }
                strut(this.into(), l100, col_data, node, k as isize, 0x18, 4, 0x34);
            }
            let mut p = CVector::default();
            let pp = GPtr::from_raw(&mut p).cast::<u8>();
            get_wheel_posn(mi, 1, pp, 0);
            set_transmission_rotation(
                this,
                frame(this, 0x17),
                automobile.wheel_position().at(1).read(),
                automobile.wheel_position().at(3).read(),
                p.x,
                p.y,
                p.z,
                0,
            );
        }
        0x1E6 => {
            let a = u86c().fmul_m(ONE_OVER_5000.get()).to_f32();
            set_component_rotation(this, frame(this, 0x14), 0, a, 1);
        }
        0x20C => {
            if automobile.info().status().get() == 5 {
                return;
            }
            let k = f32::from_bits(0xBE32_B8C3);
            set_component_rotation(this, frame(this, 0x14), 0, k, 1);
            let v = u86c()
                .fdiv(xi(i32::from(DEFAULT_COLLISION_EXTENDLIMIT.get())))
                .fadd_m(HALF.get())
                .fmul_m(ts)
                .fmul_m(ONE_FIFTIETH_871054.get())
                .fadd_m(automobile.prop_rotate().read())
                .to_f32();
            automobile.prop_rotate().write(v);
            set_component_rotation(this, frame(this, 0x15), 1, v, 1);
            set_component_rotation(this, frame(this, 0x15), 0, k, 0);
        }
        0x1BB => {
            let a = u86c().fmul_m(MINUS_ONE_OVER_10000.get()).to_f32();
            set_component_rotation(this, frame(this, 0x14), 0, a, 1);
        }
        0x20D => tow_arm(this.into(), l100),
        0x213 => {
            let a = u86c()
                .fmul_m(g::<f32>(0x8D_3144).read())
                .fdiv(xi(i32::from(HOIST_DOWN_LIMIT.get())))
                .to_f32();
            set_component_rotation(this, frame(this, 0x14), 0, a, 1);
        }
        0x212 => {
            if frame(this, 0x14).is_null() {
                return;
            }
            let mi212 = g::<GPtr<u8>>(0xA9_B910).read();
            let f = get_frame_from_id(rd::<GPtr<u8>>(mi212, 0x1C), 0x14).byte_add(0x40);
            let (px, py, pz) = (rd::<f32>(f, 0), rd::<f32>(f, 4), rd::<f32>(f, 8));
            let z = u86c().fmul_m(THREE_FIVE_THOUSANDTHS.get()).fadd_m(pz).to_f32();
            matrix_attach(l100.ptr(), frame(this, 0x14).byte_add(0x10), 0);
            matrix_set_translate_only(l100.ptr(), px, py, z);
            matrix_update_rw(l100.ptr());
        }
        0x214 => combine(this.into(), mi, l100),
        0x238 | 0x1B2 => {
            get_col_model(this);
            for (k, node) in [20isize, 22, 21, 23].into_iter().enumerate() {
                strut(this.into(), l100, col_data, node, k as isize, 8, 0, 0x30);
            }
            let a = gas_rate(this);
            set_component_rotation(this, frame(this, 0x18), 1, a, 0);
        }
        0x1B0 | 0x259 => {
            set_component_rotation(this, frame(this, 0x14), 2, automobile.doom_vertical_rotation().read(), 1);
            set_component_rotation(this, frame(this, 0x15), 0, automobile.doom_horizontal_rotation().read(), 1);
        }
        0x197 => {
            set_component_rotation(this, frame(this, 0x14), 0, automobile.doom_horizontal_rotation().read(), 1);
            set_component_rotation(this, frame(this, 0x14), 2, automobile.doom_vertical_rotation().read(), 0);
        }
        0x1DD => {
            set_component_rotation(this, frame(this, 0x14), 0, automobile.prop_rotate().read(), 1);
        }
        _ => {}
    }
}

fn tow_arm(this: Automobile, l100: &mut StackMatrix) {
    // L144: the arm angle
    let mut a = xi(i32::from(this.misc_component_angle().read()))
        .fmul_m(g::<f32>(0x8D_3144).read())
        .fdiv(xi(i32::from(HOIST_DOWN_LIMIT.get())))
        .to_f32();
    set_component_rotation(this.into(), frame(this.into(), 0x14), 0, a, 1);
    let trailer = this.vehicle_being_towed().get();
    if trailer.is_null() {
        set_component_rotation(this.into(), frame(this.into(), 0x15), 0, x(a).fchs().to_f32(), 1);
        if this.panels().at(0).frame_id().read() != 0x15 {
            return;
        }
        matrix_attach(l100.ptr(), frame(this.into(), 0x15).byte_add(0x10), 0);
        let mp = l100.ptr();
        wr::<f32>(mp, 0x24, ld(mp, 0x24).fadd_m(this.panels().at(0).rotation().x().read()).to_f32());
        wr::<f32>(mp, 0x20, ld(mp, 0x20).fadd_m(this.panels().at(0).rotation().y().read()).to_f32());
        matrix_update_rw(mp);
        return;
    }
    a = x(a).fmul_m(MINUS_ONE.get()).to_f32();
    let mut hitch = CVector::default();
    let hp = GPtr::from_raw(&mut hitch).cast::<u8>();
    if v_get_tow_hitch_pos(trailer.into(), hp, 1, this.into()) == 0 {
        return;
    }
    let mut bar = CVector::default();
    if v_get_tow_bar_pos(
        this.into(),
        GPtr::from_raw(&mut bar).cast(),
        1,
        this.vehicle_being_towed().get().ptr(),
    ) == 0
    {
        return;
    }
    let d = CVector::new(
        x(hitch.x).fsub_m(bar.x).to_f32(),
        x(hitch.y).fsub_m(bar.y).to_f32(),
        x(hitch.z).fsub_m(bar.z).to_f32(),
    );
    let m = this.matrix().get();
    let gl = g::<f32>(0x8D_3148).read();
    let v = x(d.z)
        .fmul_m(m.forward().z().read())
        .fadd(x(d.y).fmul_m(m.forward().y().read()))
        .fadd(x(d.x).fmul_m(m.forward().x().read()))
        .fdiv_m(gl)
        .to_f32();
    let asin = |v: f32| st0(sa_core::orig::x87_unary(0x82_1E70, x(v).to_f64()));
    let r = asin(v).fadd_m(a).to_f32();
    set_component_rotation(this.into(), frame(this.into(), 0x15), 0, r, 1);
    let m = this.matrix().get();
    let s = x(d.z)
        .fmul_m(m.right().z().read())
        .fadd(x(d.y).fmul_m(m.right().y().read()))
        .fadd(x(d.x).fmul_m(m.right().x().read()));
    let v2 = c(0xBF80_0000).fdiv_m(gl).fmul(s).to_f32();
    let r2 = asin(v2).to_f32();
    set_component_rotation(this.into(), frame(this.into(), 0x15), 1, r2, 0);
}

fn combine(this: Automobile, mi: GPtr<u8>, l100: &mut StackMatrix) {
    let two_pi = c(0x40C9_0FDB);
    if !le(ld(this.into(), 0x958), two_pi) {
        this.prop_rotate().write(ld(this.into(), 0x958).fsub(two_pi).to_f32());
    }
    let m = this.matrix().get();
    let sp = || {
        ld(this.into(), 0x4C)
            .fmul_m(m.forward().z().read())
            .fadd(ld(this.into(), 0x48).fmul_m(m.forward().y().read()))
            .fadd(ld(this.into(), 0x44).fmul_m(m.forward().x().read()))
    };
    let v = if !le(sp(), c(0x3DCC_CCCD)) {
        if le(sp(), c(0x3DCC_CCCD)) {
            sp()
        } else {
            c(0x3DCC_CCCD)
        }
    } else if !le(X87::zero(), sp()) {
        X87::zero()
    } else if le(sp(), c(0x3DCC_CCCD)) {
        sp()
    } else {
        c(0x3DCC_CCCD)
    };
    let r = v.fmul_m(ts()).fsubr_m(this.prop_rotate().read()).to_f32();
    this.prop_rotate().write(r);
    set_component_rotation(this.into(), frame(this.into(), 0x15), 0, r, 1);
    // Lb4: the front wheel position
    let mut wp = CVector::default();
    get_wheel_posn(mi, 0, GPtr::from_raw(&mut wp).cast(), 0);
    matrix_attach(l100.ptr(), frame(this.into(), 0x14).byte_add(0x10), 0);
    let mp = l100.ptr();
    let avg = ld(this.into(), 0x838).fadd_m(this.wheel_position().at(2).read()).fmul_m(HALF.get());
    let diff = ld(this.into(), 0x838).fsub_m(this.wheel_position().at(2).read());
    let dy = ld(mp, 0x34).fsub_m(wp.y);
    let r1 = avg.fsub_m(wp.z).fpatan(dy).fchs().to_f32();
    let r2 = diff.fpatan(x(wp.x).fabs().fadd(x(wp.x).fabs())).to_f32();
    set_component_rotation(
        this.into(),
        frame(this.into(), 0x14),
        0,
        x(r1).fadd_m(PI.get()).to_f32(),
        1,
    );
    set_component_rotation(this.into(), frame(this.into(), 0x14), 1, r2, 0);
    let m = this.matrix().get();
    // L154: the target roll
    let mut roll = 0.0f32;
    if !le(ld(m.into(), 0x28), X87::zero()) && this.getting_in_flags().read() == 0 && this.getting_out_flags().read() == 0 {
        let a = st0(sa_core::orig::x87_unary(0x82_1E70, ld(m.into(), 8).to_f64()));
        roll = a.to_f32();
        let lim = g::<f32>(0x8D_31EC).read();
        if !le(a, x(lim)) {
            roll = lim;
        } else if !ge(x(roll), x(lim).fchs()) {
            roll = x(lim).fchs().to_f32();
        }
    }
    let p = st0(sa_core::orig::x87_binary(
        0x82_2130,
        x(g::<f32>(0x8D_31E8).read()).to_f64(),
        x(ts()).to_f64(),
    ));
    let v = c(F1)
        .fsub(p)
        .fmul_m(roll)
        .fadd(p.fmul_m(this.doom_vertical_rotation().read()))
        .to_f32();
    this.doom_vertical_rotation().write(v);
    set_component_rotation(this.into(), frame(this.into(), 1), 1, v, 1);
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A45C0, conv = thiscall, name = "CAutomobile::DoHoverSuspensionRatios", expect = "83 EC 70 55 8B E9",
           this = "CAutomobile", route = "L2", hazards = "none")]
    pub fn do_hover_suspension_ratios(self) {
        use sa_math::fpu::{fcom_any, fcom_parity, f32_of};
        let k = f32::from_bits;
        if !fcom_parity(x(self.matrix().get().up().z().read()), x(k(0x3E99_999A)), 5) {
            return;
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) {
            return;
        }
        let col_data = rd::<GPtr<u8>>(get_col_model(self.into()), 0x2C);
        for i in 0..4isize {
            let line = rd::<GPtr<u8>>(col_data, 0x10).byte_add(i * 0x20);
            let cp = self.ptr().byte_add(0x724 + i * 0x2C);
            let ratio = self.ptr().byte_add(0x7D4 + i * 4);
            let mut t = [0f32; 3];
            let o = matrix_mul_vector(sa_core::field::ptr_of(&mut t), GPtr::<u8>::from(self.matrix().read()), line);
            let s = [rd::<f32>(o, 0), rd::<f32>(o, 4), rd::<f32>(o, 8)];
            let mut t2 = [0f32; 3];
            let o = matrix_mul_vector(sa_core::field::ptr_of(&mut t2), GPtr::<u8>::from(self.matrix().read()), line.byte_add(0x10));
            let e = [rd::<f32>(o, 0), rd::<f32>(o, 4), rd::<f32>(o, 8)];
            let ground = if fcom_parity(x(rd::<f32>(ratio, 0)), x(1.0), 5) { k(0xC2C8_0000) } else { rd::<f32>(cp, 8) };
            let mut level = [0f32; 1];
            if get_water_level(e[0], e[1], e[2], sa_core::field::ptr_of(&mut level), 0, GPtr::NULL) == 0 {
                continue;
            }
            let level = level[0];
            if fcom_any(x(level), x(ground), 0x41) {
                continue;
            }
            if fcom_parity(x(s[2]).fsub_m(ONE.get()), x(level), 5) {
                continue;
            }
            let r = if !fcom_parity(x(level), x(e[2]), 0x41) {
                k(0x3F7F_FF58)
            } else if !fcom_any(x(level), x(s[2]), 0x41) {
                0.0
            } else {
                f32_of(x(s[2]).fsub_m(level).fdiv(x(s[2]).fsub_m(e[2])))
            };
            wr::<f32>(ratio, 0, r);
            let r = rd::<f32>(ratio, 0);
            wr::<u8>(cp, 0x23, 0x27);
            let px = f32_of(x(f32_of(x(e[0]).fsub_m(s[0]).fmul_m(r))).fadd_m(s[0]));
            let py = f32_of(x(e[1]).fsub_m(s[1]).fmul_m(r).fadd_m(s[1]));
            wr::<f32>(cp, 0, px);
            wr::<f32>(cp, 4, py);
            wr::<f32>(cp, 8, level);
            wr::<u32>(cp, 0x10, 0);
            wr::<u32>(cp, 0x14, 0);
            wr::<u32>(cp, 0x18, 0x3F80_0000);
        }
    }
}

const FX_SPLASH: usize = 0xA9_AE30;
const CAMERA: usize = 0xB6_F028;
const K_SPLASH_RANGE_SQ: f64 = 100.0;

/// Only within 10 of the camera (`(dz*dz + dy*dy) + dx*dx` of camera - vehicle against the double
/// 100; NaN passes). For every triangle of the col model: its corners through the matrix (`V0 / V1
/// / V2`), `e1 = V1 - V0`, `e2 = V2 - V1` (f32), and `1 - _ftol(Rain * -2.0)` splash particles at
/// `V0 + e1 * t1 + e2 * (t2 * t1)` (t1 / t2 the rand() fractions, t1 an f32; the x / y products of
/// `e1` and every product of `e2` but its x stored through f32 as the bytes order them;
/// gta-reversed draws two independent fractions) with zero velocity and the prt mult (1, 1, 1,
/// 0.35, 0.02, 0, 0.03), `AddParticle(.., 0, prt, -1.0, 1.2, 0.6, 0)`.
#[hook(addr = 0x6DDF60, conv = thiscall, name = "CVehicle::AddWaterSplashParticles", this = "CVehicle",
       expect = "81 EC C4 00 00 00 53", route = "L2", hazards = "heap-writes",
       note = "splash particles; consumes two rand() values per particle")]
pub fn add_water_splash_particles(this: Vehicle) {
    let tp = sa_world::world::common::entity_pos(this.into());
    let cam = GPtr::<u8>::from_addr(CAMERA);
    let cp = sa_world::world::common::entity_pos(cam);
    let d = |o: isize| x(rd::<f32>(cp, o)).fsub_m(rd::<f32>(tp, o));
    let (dx, dy, dz) = (d(0), d(4), d(8));
    let sq = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    if !sq.fcom(X87::from_f64_exact(K_SPLASH_RANGE_SQ)).test_any(0x41) {
        return;
    }
    let cd = rd::<GPtr<u8>>(get_col_model(this.into()), 0x2C);
    let n = i32::from(rd::<i16>(cd, 4));
    for t in 0..n {
        let corner = |k: isize| {
            let idx = i32::from(rd::<u16>(rd::<GPtr<u8>>(cd, 0x18), t as isize * 8 + 2 * k));
            let mut p = CVector::default();
            get_triangle_point(cd.cast(), GPtr::from_raw(&mut p), idx);
            let mut out = CVector::default();
            read_vec(matrix_mul_vector(vp(&mut out), GPtr::<u8>::from(this.matrix().read()), vp(&mut p)))
        };
        let v0 = corner(0);
        let v1 = corner(1);
        let v2 = corner(2);
        let mut prt = [0u32; 7];
        let pp = GPtr::from_raw(prt.as_mut_ptr()).cast::<u8>();
        fx_prt_mult_ctor(pp, 1.0, 1.0, 1.0, f32::from_bits(0x3EB3_3333), f32::from_bits(0x3CA3_D70A), 0.0,
            f32::from_bits(0x3CF5_C28F));
        let sub = |a: f32, b: f32| f32_of(x(a).fsub_m(b));
        let e1 = CVector::new(sub(v1.x, v0.x), sub(v1.y, v0.y), sub(v1.z, v0.z));
        let e2 = CVector::new(sub(v2.x, v1.x), sub(v2.y, v1.y), sub(v2.z, v1.z));
        let count = 1i32.wrapping_sub(ftol32(x(RAIN.get()).fmul_m(MINUS_TWO.get())));
        let mut left = count;
        while left > 0 {
            let k = ONE_OVER_32767.get();
            let t1 = f32_of(xi(rand_at(0x6D_E10D)).fmul_m(k));
            let s = xi(rand_at(0x6D_E124)).fmul_m(k).fmul_m(t1);
            let e2x = x(e2.x).fmul(s);
            let e2y = f32_of(x(e2.y).fmul(s));
            let e2z = f32_of(x(e2.z).fmul(s));
            let px = f32_of(x(e1.x).fmul_m(t1).fadd_m(v0.x));
            let py = f32_of(x(e1.y).fmul_m(t1).fadd_m(v0.y));
            let pz = f32_of(x(f32_of(x(e1.z).fmul_m(t1))).fadd_m(v0.z));
            let mut pos = CVector::new(f32_of(x(px).fadd(e2x)), f32_of(x(py).fadd_m(e2y)), f32_of(x(pz).fadd_m(e2z)));
            let mut vel = CVector::default();
            fx_add_particle(g::<GPtr<u8>>(FX_SPLASH).read(), vp(&mut pos), vp(&mut vel), 0, pp, 0xBF80_0000,
                f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
            left -= 1;
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PRE_RENDER, HOOK_AUTOMOBILE_DO_HOVER_SUSPENSION_RATIOS, HOOK_ADD_WATER_SPLASH_PARTICLES];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
