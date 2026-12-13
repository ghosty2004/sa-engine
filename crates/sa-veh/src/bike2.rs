//! `CBike` (0x814 bytes), `CBmx` (0x838 bytes) and
//! `CRideAnimData` (0x1C bytes). Ported from the 1.0 US bytes; gta-reversed `Bike.cpp` / `Bmx.cpp` as
//! reading aids. `bool` results set only AL (callers test AL).

use sa_core::views::{EntityFlags};
use crate::rdata::{MINUS_ONE_TWENTIETH_871290, TWENTY_FIVE_871514, ONE_FIFTH_871518};
use sa_core::rdata::{HALF, ONE, TWO_PI, ZERO, ONE_HUNDREDTH, NINETEEN_TWENTIETHS};
use sa_core::views::{MatrixLink};
use sa_world::views::{Ped};
use sa_world::views::{VehicleRenderLightsFlags};
use sa_core::view::View;
use crate::views::{Bike};
use sa_core::views::{Entity};
use sa_world::views::{VehicleKind};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, g, jne_mask, rd, wr, x};
use sa_core::timer::TIME_MS;
use sa_core::timer::TIME_STEP;


pub use crate::bindings::vehicle_destructor;
pub use sa_anim::bindings::assoc_set_current_time;
pub use sa_core::bindings::cross_product;
pub use sa_core::bindings::find_player_ped;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_mul_assign;
pub use sa_core::bindings::matrix_rotate_y;
pub use sa_core::bindings::matrix_set_rotate_x;
pub use sa_stream::bindings::ped_is_player;
pub use sa_world::bindings::apply_move_speed;
pub use sa_world::bindings::apply_turn_speed;
pub use sa_world::bindings::audio_terminate;
pub use sa_core::bindings::bike_ctor as bike_constructor_call;
pub use sa_world::bindings::check_collision;
pub use sa_world::bindings::entity_get_col_model;
pub use sa_world::bindings::get_pad_from_player;
pub use sa_world::bindings::skip_physics;
pub use crate::bindings::do_head_light_beam;
pub use crate::bindings::vehicle_delete;
pub use crate::bindings::vehicle_render;
pub use sa_anim::bindings::assoc_set_finish_callback;
pub use sa_core::bindings::clump_get_association;
pub use sa_core::bindings::matrix_assign;
pub use sa_core::bindings::rw_matrix_transform;
pub use sa_world::bindings::anim_blend_animation as blend_animation;
pub use crate::bindings::bike_calculate_lean_matrix as calculate_lean_matrix_call;
pub use sa_world::bindings::matrix_copy_ctor;
pub use crate::bindings::process_rider_anims;
use sa_world::views::VehicleFlags;
use sa_input::views::Pad;
use sa_stream::views::ColModel;
use sa_core::views::PhysicalFlags;
orig! {
    pub fn bike_destructor_call(bk: GPtr<u8>) = thiscall 0x6B57A0 => destructor;
    pub fn bmx_destructor_call(bk: GPtr<u8>) = thiscall 0x6BF9D0 => crate::views::Bike::bmx_destructor_port;
    pub fn ride_anim_data_dtor_call(r: GPtr<u8>) = thiscall 0x6D0B30 => ride_anim_data_destructor;
    pub fn rw_render_state_get(state: u32, out: GPtr<u32>) -> i32 = cdecl table 0xC97B24 0x24 => unported;
    pub fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
    pub fn bike_process_control(bk: GPtr<u8>) = thiscall 0x6B9250 => unported;
    pub fn mi_vslot_38(mi: GPtr<u8>) -> i32 = thiscall vslot 0x38 => unported;
}

/// A stack `CMatrix` (0x48 bytes) as the inlined default constructor leaves it: only the attach
/// matrix pointer (+0x40) and the owns flag (+0x44) cleared.
#[repr(C, align(4))]
pub(crate) struct StackMatrix([u8; 0x48]);

impl StackMatrix {
    pub(crate) fn new() -> StackMatrix {
        StackMatrix([0; 0x48])
    }
    pub(crate) fn ptr(&mut self) -> GPtr<u8> {
        GPtr::from_raw(self.0.as_mut_ptr())
    }
}

/// 7 zero dwords; returns `this`.
#[hook(addr = 0x6D0B10, conv = thiscall, name = "CRideAnimData::CRideAnimData", expect = "8B C1 33 C9 89 08", this = "CRideAnimData")]
pub fn ride_anim_data_constructor(r: GPtr<u8>) -> GPtr<u8> {
    for k in 0..7 {
        wr::<u32>(r, 4 * k, 0);
    }
    r
}

pub fn ride_anim_data_destructor(_r: GPtr<u8>) {}

/// `CBike::~CBike` (0x6B57A0): restores the CBike vtable, terminates the audio entity, destroys the ride
/// animation data and the lean matrix, then runs the CVehicle destructor.
pub fn destructor(bk: Bike) {
    bk.vtable().write(0x0087_1360);
    audio_terminate(bk.ptr().byte_add(0x138));
    ride_anim_data_dtor_call(bk.ptr().byte_add(0x640));
    matrix_dtor(bk.ptr().byte_add(0x5CC));
    vehicle_destructor(bk.into());
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B8950, conv = thiscall, name = "CBike::`scalar deleting destructor'", expect = "56 8B F1 E8 48 CE FF FF", this = "CBike")]
    pub fn scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        bike_destructor_call(self.into());
        if flags & 1 != 0 {
            vehicle_delete(self.into());
        }
        self.into()
    }

    #[hook(addr = 0x6BF9D0, conv = thiscall, name = "CBmx::~CBmx", expect = "6A FF 68 C8 83 84 00", this = "CBmx")]
    pub fn bmx_destructor(self) {
        self.vtable().write(0x0087_1528);
        audio_terminate(self.ptr().byte_add(0x138));
        bike_destructor_call(self.into());
    }

    #[hook(addr = 0x6C0570, conv = thiscall, name = "CBmx::`scalar deleting destructor'", expect = "56 8B F1 E8 58 F4 FF FF", this = "CBmx")]
    pub fn bmx_scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        bmx_destructor_call(self.into());
        if flags & 1 != 0 {
            vehicle_delete(self.into());
        }
        self.into()
    }

    #[hook(addr = 0x6BF400, conv = thiscall, name = "CBike::ProcessDrivingAnims", expect = "F7 41 1C 00 00 02 00", this = "CBike")]
    pub fn process_driving_anims(self, ped: GPtr<u8>, _blend: u32) {
        if Entity::from(self).flags().read().contains(EntityFlags::OFFSCREEN) && self.info().status().get() != 0 {
            return;
        }
        process_rider_anims(ped, self.into(), self.ptr().byte_add(0x640), GPtr::<u8>::from(self.bike_handling().read()), 0);
    }

    #[hook(addr = 0x6BDE20, conv = thiscall, name = "CBike::Render", expect = "51 56 8D 44 24 04", this = "CBike")]
    pub fn render(self) {
        let mut saved: u32 = 0;
        rw_render_state_get(0x1E, GPtr::from_raw(&raw mut saved));
        rw_render_state_set(0x1E, 1);
        self.time_till_we_need_this_car().write(TIME_MS.get().wrapping_add(0xBB8));
        vehicle_render(self.into());
        if self.render_lights_flags().read().contains(VehicleRenderLightsFlags::RIGHT_FRONT) {
            calculate_lean_matrix_call(self);
            do_head_light_beam(self.into(), 0, self.ptr().byte_add(0x5CC), 1);
        }
        rw_render_state_set(0x1E, saved);
    }

    /// Once per frame (+0x5C8): lean = +0x648; stack matrix `SetRotateX(|lean| * -0.05
    /// (0x871290))`, `RotateY(lean)`; leanMatrix (+0x5CC) = matrix * that; its position +=
    /// (colModel min.z * up) * (1 - cos(lean)), with the x87 order and f32 stores of the original.
    #[hook(addr = 0x6B7150, conv = thiscall, name = "CBike::CalculateLeanMatrix", expect = "90 E9 A6 A8 D4 FF", this = "CBike")]
    pub fn calculate_lean_matrix(self) {
        if self.lean_matrix_calculated().read_raw() != 0 {
            return;
        }
        let mut m = StackMatrix::new();
        let mp = m.ptr();
        let lean_bits = self.ride_anim_data().lean_angle().bits().read();
        let ang = x(f32::from_bits(lean_bits & 0x7FFF_FFFF)).fmul_m(MINUS_ONE_TWENTIETH_871290.get());
        matrix_set_rotate_x(mp, f32_of(ang));
        matrix_rotate_y(mp, self.ride_anim_data().lean_angle().read());
        let lean_m = self.ptr().byte_add(0x5CC);
        matrix_assign(lean_m, GPtr::<u8>::from(self.matrix().read()));
        matrix_mul_assign(lean_m, mp);
        let lean = self.ride_anim_data().lean_angle().read();
        let col = entity_get_col_model(self.into());
        let r = x(ColModel::from(col).bound_box().min().z().read());
        let mat: MatrixLink = self.matrix().get();
        let rz = r.fmul_m(mat.up().z().read());
        let ry = f32_of(r.fmul_m(mat.up().y().read()));
        let rx = r.fmul_m(mat.up().x().read());
        self.lean_matrix_calculated().write_raw(1);
        let rx = f32_of(rx);
        let k = f32_of(x(lean).fcos().fsubr_m(ONE.get()));
        let vz = rz.fmul_m(k);
        let vy = x(ry).fmul_m(k);
        let vx = x(rx).fmul_m(k);
        self.lean_matrix().pos().x().write(f32_of(vx.fadd_m(self.lean_matrix().pos().x().read())));
        self.lean_matrix().pos().y().write(f32_of(vy.fadd_m(self.lean_matrix().pos().y().read())));
        self.lean_matrix().pos().z().write(f32_of(vz.fadd_m(self.lean_matrix().pos().z().read())));
        matrix_dtor(mp);
    }
}

/// Of an anim association (`fcomp; test ah, 41h; jne` not taken).
fn blend_above(assoc: GPtr<u8>) -> bool {
    !jne_mask(x(rd::<f32>(assoc, 0x18)), x(ONE_HUNDREDTH.get()), 0x41)
}

fn anim_wave(assoc: GPtr<u8>, phase: f32) -> sa_math::x87::X87 {
    let hier = rd::<GPtr<u8>>(assoc, 0x14);
    x(rd::<f32>(assoc, 0x20))
        .fdiv_m(rd::<f32>(hier, 0x10))
        .fmul_m(TWO_PI.get())
        .fadd_m(phase)
        .fsin()
        .fmul_m(rd::<f32>(assoc, 0x18))
}

#[hook]
impl Bike {
    #[hook(addr = 0x6BFA30, conv = thiscall, name = "CBmx::ProcessControl", expect = "51 56 8B F1 E8 17 98 FF FF", this = "CBmx")]
    pub fn bmx_process_control(self) {
        bike_process_control(self.into());
        if Entity::from(self).flags().read().contains(EntityFlags::WAS_POSTPONED) || self.info().status().get() != 0 {
            return;
        }
        let driver: Ped = self.driver().get();
        if driver.is_null() {
            return;
        }
        let assoc = clump_get_association(driver.rw_object().read(), 0xD0);
        let mtb = self.model_index().read() == 0x1FE;
        if !assoc.is_null() && blend_above(assoc) {
            let s = g::<f32>(if mtb { 0x8D3298 } else { 0x8D3290 }).read();
            let v = anim_wave(assoc, g::<f32>(0x8D328C).read()).fmul(x(s));
            wr::<f32>(self.into(), 0x81C, f32_of(v));
            return;
        }
        let s = g::<f32>(if mtb { 0x8D329C } else { 0x8D3294 }).read();
        let driver: Ped = self.driver().get();
        let assoc = clump_get_association(driver.rw_object().read(), 0xCF);
        if !assoc.is_null() && blend_above(assoc) {
            let v = anim_wave(assoc, g::<f32>(0xC1C820).read())
                .fmul_m(s)
                .fadd_m(self.ride_anim_data().lean_angle().read());
            self.ride_anim_data().lean_angle().write(f32_of(v));
        }
        let v = x(rd::<f32>(self.into(), 0x81C)).fmul_m(NINETEEN_TWENTIETHS.get());
        wr::<f32>(self.into(), 0x81C, f32_of(v));
    }
}

/// With applySpeed: apply move/turn speed and, while CheckCollision hits (5 retries at most),
/// restore the matrix and apply again.
pub(crate) fn control_collision_check(v: GPtr<u8>, apply_speed: u32, ratio_src: usize, ratios_off: isize) {
    let bike = Bike::from(v);
    let mut saved = StackMatrix::new();
    let sp = saved.ptr();
    matrix_copy_ctor(sp, GPtr::<u8>::from(bike.matrix().read()));
    bike.flags().update(|f| f - EntityFlags::IS_STUCK);
    skip_physics(v);
    let r = g::<u32>(ratio_src).read();
    bike.physical_flags().write(PhysicalFlags::from_bits_retain(bike.physical_flags().read().bits() & 0xFFFF_6FFF));
    bike.moving_speed().write(0.0);
    for k in 0..4 {
        wr::<u32>(v, ratios_off + 4 * k, r);
    }
    if apply_speed as u8 != 0 {
        apply_move_speed(v);
        apply_turn_speed(v);
        let mut n: u16 = 0;
        while check_collision(v) != 0 {
            let c = n;
            n = n.wrapping_add(1);
            if c >= 5 {
                break;
            }
            matrix_assign(GPtr::<u8>::from(bike.matrix().read()), sp);
            apply_move_speed(v);
            apply_turn_speed(v);
        }
    } else {
        let f = bike.flags().read().bits();
        let bit = f & 1;
        bike.flags().write(EntityFlags::from_bits_retain(f & 0xFFFF_FFFE));
        check_collision(v);
        let f = bike.flags().read().bits();
        bike.flags().write(EntityFlags::from_bits_retain(f ^ ((bit ^ f) & 1)));
    }
    bike.flags().write(EntityFlags::from_bits_retain((bike.flags().read().bits() & 0xFFFF_FFEF) | 0x20));
    matrix_dtor(sp);
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B6620, conv = thiscall, name = "CBike::ProcessControlCollisionCheck", expect = "6A FF 68 38 82 84 00", this = "CBike")]
    pub fn process_control_collision_check(self, apply_speed: u32) {
        control_collision_check(self.into(), apply_speed, 0x871284, 0x710);
    }
}

/// The world-space RwMatrix of `frame` as the original builds it: a copy of the frame's matrix
/// (+0x10), transformed (post-concat) by each parent (+4) until null or back at `frame`.
fn frame_world_matrix(frame: GPtr<u8>, m: GPtr<u8>) {
    for k in 0..16 {
        wr::<u32>(m, 4 * k, rd::<u32>(frame, 0x10 + 4 * k));
    }
    let mut p = rd::<GPtr<u8>>(frame, 4);
    while !p.is_null() {
        rw_matrix_transform(m, p.byte_add(0x10), 2);
        p = rd::<GPtr<u8>>(p, 4);
        if p == frame {
            break;
        }
    }
}

#[hook]
impl Bike {
    /// With the world positions of nodes +0x5B0 (P) and +0x5B4 (Q): +0x82C = P.y - Q.y and +0x830 =
    /// P.y / (P.y - Q.y) (x87 value, not the stored one).
    #[hook(addr = 0x6BF820, conv = thiscall, name = "CBmx::Constructor", expect = "6A FF 68 A8 83 84 00", this = "CBmx")]
    pub fn bmx_constructor(self, model: i32, created_by: u32) -> GPtr<u8> {
        bike_constructor_call(self.into(), model, created_by);
        self.vtable().write(0x0087_1528);
        let mi = sa_core::pools::MODEL_INFO_PTRS
            .ptr()
            .cast::<GPtr<u8>>()
            .wrapping_index(model)
            .read();
        self.sub_kind().write(VehicleKind::from_raw(0xA_i32));
        let idx = mi_vslot_38(mi);
        let grp = g::<i32>(0xB5D4BC).byte_add((idx.wrapping_shl(5)) as isize).read();
        self.ride_anim_data().anim_group().write(grp);
        if !(7..=9).contains(&grp) {
            self.ride_anim_data().anim_group().write(7);
        }
        for k in 0..6 {
            wr::<u32>(self.into(), 0x814 + 4 * k, 0);
        }
        self.fix_left_hand().write(0);
        self.fix_right_hand().write(0);
        wr::<u8>(self.into(), 0x834, 0);
        let mut m = [0u32; 16];
        let mp = GPtr::from_raw(m.as_mut_ptr()).cast::<u8>();
        frame_world_matrix(self.bike_nodes().at(4).read().into(), mp);
        let py = rd::<f32>(mp, 0x34);
        frame_world_matrix(self.bike_nodes().at(5).read().into(), mp);
        let d = x(py).fsub_m(rd::<f32>(mp, 0x34));
        wr::<f32>(self.into(), 0x82C, f32_of(d));
        wr::<f32>(self.into(), 0x830, f32_of(x(py).fdiv(d)));
        self.into()
    }
}

/// With the matrix's forward F and up U, side = F x (0,0,1), side2 = side x F, D = side . U (y, z,
/// x order), H = colModel max.z - max.x when greater, else 0: out = F * (b.y - a.y) + side * ((b.x
/// - a.x) + H * D) + side2 * (b.z - a.z) + position (the matrix's, else the placeable's +4). The
/// x87 stack order and the f32 temporaries of the original are kept. Returns `out` (EAX).
#[hook(addr = 0x6BF230, conv = thiscall, name = "CBike::GetCorrectedWorldDoorPosition", expect = "83 EC 30 56 8B F1", this = "CBike")]
#[allow(clippy::too_many_arguments)]
pub fn get_corrected_world_door_position(
    bk: Bike,
    out: GPtr<u8>,
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
) -> GPtr<u8> {
    let mut v0 = [0.0f32, 0.0, 1.0];
    let mut side = [0f32; 3];
    let mut side2 = [0f32; 3];
    let v0p = GPtr::from_raw(v0.as_mut_ptr()).cast::<u8>();
    let sp = GPtr::from_raw(side.as_mut_ptr()).cast::<u8>();
    let s2p = GPtr::from_raw(side2.as_mut_ptr()).cast::<u8>();
    cross_product(sp, GPtr::<u8>::from(bk.matrix().read()).byte_add(0x10), v0p);
    cross_product(s2p, sp, GPtr::<u8>::from(bk.matrix().read()).byte_add(0x10));
    let (side, side2) = (sp.cast::<[f32; 3]>().read(), s2p.cast::<[f32; 3]>().read());
    let mat: MatrixLink = bk.matrix().get();
    let d = x(side[1])
        .fmul_m(mat.up().y().read())
        .fadd(x(side[2]).fmul_m(mat.up().z().read()))
        .fadd(x(side[0]).fmul_m(mat.up().x().read()));
    let d = f32_of(d);
    let col = entity_get_col_model(bk.into());
    let h = if jne_mask(x(ColModel::from(col).bound_box().max().z().read()), x(ColModel::from(col).bound_box().max().x().read()), 0x41) {
        x(ZERO.get())
    } else {
        x(ColModel::from(col).bound_box().max().z().read()).fsub_m(ColModel::from(col).bound_box().max().x().read())
    };
    let e = x(by).fsub_m(ay);
    for k in 0..3 {
        wr::<u32>(out, 4 * k, 0);
    }
    let mat: MatrixLink = bk.matrix().get();
    let fx = e.fmul_m(mat.forward().x().read());
    let l20 = f32_of(e.fmul_m(mat.forward().y().read()));
    let l24 = f32_of(e.fmul_m(mat.forward().z().read()));
    let v = fx.fadd_m(rd::<f32>(out, 0));
    let s38 = f32_of(v);
    wr::<f32>(out, 0, s38);
    let v = x(l20).fadd_m(rd::<f32>(out, 4));
    let s8 = f32_of(v);
    wr::<f32>(out, 4, s8);
    let v = x(l24).fadd_m(rd::<f32>(out, 8));
    let sc = f32_of(v);
    wr::<f32>(out, 8, sc);
    let f = x(bx).fsub_m(ax);
    let gg = f.fadd(h.fmul_m(d));
    let l10x = x(side[0]).fmul(gg);
    let l20 = f32_of(x(side[1]).fmul(gg));
    let l24 = f32_of(x(side[2]).fmul(gg));
    let xx = x(s38).fadd(l10x);
    wr::<f32>(out, 0, f32_of(xx));
    let yy = x(s8).fadd_m(l20);
    wr::<f32>(out, 4, f32_of(yy));
    let zz = x(sc).fadd_m(l24);
    let s38 = f32_of(zz);
    wr::<f32>(out, 8, s38);
    let kk = x(bz).fsub_m(az);
    let l28x = x(side2[0]).fmul(kk);
    let t40 = f32_of(x(side2[1]).fmul(kk));
    let t44 = f32_of(x(side2[2]).fmul(kk));
    let xx = xx.fadd(l28x);
    let t48 = f32_of(xx);
    wr::<f32>(out, 0, t48);
    let yy = yy.fadd_m(t40);
    wr::<f32>(out, 4, f32_of(yy));
    let zz = x(s38).fadd_m(t44);
    wr::<f32>(out, 8, f32_of(zz));
    let m: MatrixLink = bk.matrix().get();
    let pos = if m.is_null() {
        bk.ptr().byte_add(4)
    } else {
        m.ptr().byte_add(0x30)
    };
    wr::<f32>(out, 0, f32_of(x(t48).fadd_m(rd::<f32>(pos, 0))));
    wr::<f32>(out, 4, f32_of(yy.fadd_m(rd::<f32>(pos, 4))));
    wr::<f32>(out, 8, f32_of(zz.fadd_m(rd::<f32>(pos, 8))));
    out
}

fn fade_out(assoc: GPtr<u8>) {
    wr::<u8>(assoc, 0x2E, rd::<u8>(assoc, 0x2E) | 5);
    wr::<u32>(assoc, 0x1C, 0xC100_0000);
}

#[hook]
impl Bike {
    #[hook(addr = 0x6C0590, conv = thiscall, name = "CBmx::ProcessBunnyHop", expect = "53 55 56 57 8B F9", this = "CBmx")]
    pub fn bmx_process_bunny_hop(self) {
        let zero = ZERO.get();
        let step = || TIME_STEP.get();
        let mut assoc = GPtr::<u8>::NULL;
        let driver: Ped = self.driver().get();
        if !driver.is_null() {
            assoc = clump_get_association(driver.rw_object().read(), 0xCE);
        }
        if self.info().status().get() != 0
            || GPtr::<u8>::from(self.driver().read()).is_null()
            || ped_is_player(GPtr::<u8>::from(self.driver().read())) == 0
        {
            if !assoc.is_null() {
                fade_out(assoc);
            }
            return;
        }
        let pad = get_pad_from_player(GPtr::<u8>::from(self.driver().read()));
        if rd::<u16>(pad, 8) != 0
            && rd::<u16>(pad, 0x38) == 0
            && Pad::from(pad).disable_player_controls().read().bits() == 0
            && !x(rd::<f32>(self.into(), 0x814)).fcom(x(zero)).test_parity(0x44)
        {
            let grp = rd::<u32>(self.into(), 0x640);
            let drv: Ped = self.driver().get();
            wr::<f32>(self.into(), 0x814, f32_of(x(step()).fadd_m(rd::<f32>(self.into(), 0x814))));
            assoc = blend_animation(drv.rw_object().read(), grp, 0xCE, 8.0);
            assoc_set_current_time(assoc, 0.0);
            wr::<u8>(assoc, 0x2E, rd::<u8>(assoc, 0x2E) & 0xFE);
        }
        let mut fade = true;
        if !jne_mask(x(rd::<f32>(self.into(), 0x814)), x(zero), 0x41) {
            if Pad::from(pad).disable_player_controls().read().bits() == 0 {
                if assoc.is_null() {
                    wr::<u32>(self.into(), 0x814, 0);
                    return;
                }
                fade = false;
                let flags = rd::<u8>(assoc, 0x2E);
                if flags & 1 == 0 {
                    if rd::<u16>(pad, 8) != 0 {
                        let max = TWENTY_FIVE_871514.get();
                        let v = x(step()).fadd_m(rd::<f32>(self.into(), 0x814));
                        wr::<f32>(self.into(), 0x814, f32_of(v));
                        if !jne_mask(v, x(max), 0x41) {
                            wr::<u32>(self.into(), 0x814, TWENTY_FIVE_871514.get().to_bits());
                        }
                        let t = x(rd::<f32>(self.into(), 0x814))
                            .fdiv_m(TWENTY_FIVE_871514.get())
                            .fmul_m(ONE_FIFTH_871518.get());
                        assoc_set_current_time(assoc, f32_of(t));
                    } else {
                        let c = ONE_FIFTH_871518.get();
                        if !x(rd::<f32>(assoc, 0x20)).fcom(x(c)).test_parity(0x05) {
                            let hier = rd::<GPtr<u8>>(assoc, 0x14);
                            let t = x(c).fsub_m(rd::<f32>(assoc, 0x20)).fdiv_m(c);
                            let u = x(rd::<f32>(hier, 0x10)).fsub_m(c);
                            let v = t.fmul(u).fadd_m(c);
                            assoc_set_current_time(assoc, f32_of(v));
                        }
                        let speed = g::<u32>(0x871524).read();
                        wr::<u8>(assoc, 0x2E, rd::<u8>(assoc, 0x2E) | 1);
                        wr::<u32>(assoc, 0x24, speed);
                        assoc_set_finish_callback(assoc, 0x6C_0390, self.ptr().addr() as u32);
                    }
                }
            } else {
                wr::<u32>(self.into(), 0x814, 0);
            }
        }
        if fade {
            if assoc.is_null() {
                return;
            }
            fade_out(assoc);
        }
        if jne_mask(x(rd::<f32>(assoc, 0x18)), x(HALF.get()), 0x41) {
            return;
        }
        self.gas_pedal().write(0.0);
        let pd = rd::<GPtr<u8>>(find_player_ped(-1), 0x480);
        wr::<u32>(pd, 0x1C, 0);
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
            return;
        }
        let one = ONE.get();
        let below = |o: isize| !x(rd::<f32>(self.into(), o)).fcom(x(one)).test_parity(0x05);
        if below(0x710) || below(0x714) || below(0x718) || below(0x71C) {
            wr::<u8>(self.into(), 0x834, 1);
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_RIDE_ANIM_DATA_CONSTRUCTOR,
    HOOK_BIKE_SCALAR_DELETING_DESTRUCTOR,
    HOOK_BIKE_BMX_DESTRUCTOR,
    HOOK_BIKE_BMX_SCALAR_DELETING_DESTRUCTOR,
    HOOK_BIKE_PROCESS_DRIVING_ANIMS,
    HOOK_BIKE_RENDER,
    HOOK_BIKE_CALCULATE_LEAN_MATRIX,
    HOOK_BIKE_BMX_PROCESS_CONTROL,
    HOOK_BIKE_PROCESS_CONTROL_COLLISION_CHECK,
    HOOK_BIKE_BMX_CONSTRUCTOR,
    HOOK_GET_CORRECTED_WORLD_DOOR_POSITION,
    HOOK_BIKE_BMX_PROCESS_BUNNY_HOP,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
