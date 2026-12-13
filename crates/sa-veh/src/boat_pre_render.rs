//! `CBoat::PreRender`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_core::views::{PhysicalFlags};
use crate::rdata::{FIVE_POINT_092958};
use sa_core::rdata::{ONE, TWO_HUNDRED_FIFTY_FIVE, ONE_FIFTIETH};
use sa_core::view::View;
use crate::views::{Boat};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, ftol32, g, jne_mask, jp5, rd, wr, x};

use crate::bindings::door_process;
use crate::bindings::vehicle_pre_render;
use sa_rwcore::bindings::frame_get_ltm;
use sa_core::bindings::fx_play;
use sa_core::bindings::fx_stop;
use sa_core::bindings::matrix_attach;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_rotate;
use sa_core::bindings::matrix_update_rw;
use sa_core::bindings::rw_matrix_update;
use sa_rwcore::bindings::frame_for_all_objects;
use sa_stream::bindings::get_first_object;
use crate::bindings::set_component_atomic_alpha;
use sa_world::bindings::fx_copy_parent_matrix;
use sa_world::bindings::fx_create_system as create_fx_system;
use sa_world::bindings::fx_get_play_status;
use sa_world::bindings::fx_set_const_time;
use sa_world::bindings::fx_set_local_particles;
use sa_world::bindings::fx_system_set_matrix as fx_set_matrix;
use sa_world::bindings::multiply3x3 as multiply_3x3;
use crate::bindings::set_component_rotation;
orig! {
    fn call_render_cb(f: u32, atomic: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    pub(crate) fn do_boat_splashes(v: GPtr<u8>, speed: f32) = thiscall 0x6DD130 => crate::boat_physics::do_boat_splashes;
}

use sa_core::field::ptr_of as buf;
use sa_core::timer::TIME_STEP;

/// Of the three floats at `p` as the original sums them (`(x*x + y*y) + z*z`, FSQRT).
fn length(p: GPtr<u8>) -> f32 {
    let (vx, vy, vz) = (x(rd::<f32>(p, 0)), x(rd::<f32>(p, 4)), x(rd::<f32>(p, 8)));
    f32_of(vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt())
}

fn frame_atomic(frame: GPtr<u8>) -> GPtr<u8> {
    let mut a = [0u32; 1];
    frame_for_all_objects(frame, 0x6A_0750, GPtr::<u8>::addr(buf(&mut a)) as u32);
    GPtr::from_addr(a[0] as usize)
}

#[hook]
impl Boat {
    #[hook(addr = 0x6F1180, conv = thiscall, name = "CBoat::PreRender", this = "CBoat",
           expect = "6A FF 68 18 89 84 00",
           route = "L2", hazards = "heap-writes",
           note = "creates/plays the propeller FxSystems and writes RW frames; the CMatrix lives on the Rust stack; the SEH frame is not reproduced")]
    pub fn pre_render(self) {
        vehicle_pre_render(self.into());
        self.contact_surface_brightness().write(f32::from_bits(0x3F00_0000));
        let mut mat = [0u32; 0x12];
        let m = buf(&mut mat);
        for o in [0x5BCisize, 0x5C8, 0x5CC] {
            let a = f32_of(x(self.steer_angle().read()).fchs());
            set_component_rotation(self.into(), rd::<GPtr<u8>>(self.ptr(), o), 2, a, 1);
        }
        let mut f = x(self.engine_speed().read()).fmul_m(FIVE_POINT_092958.get());
        if !jp5(x(ONE.get()), f) {
            f = x(ONE.get());
        }
        let alpha = ftol32(x(ONE.get()).fsub(f).fmul_m(TWO_HUNDRED_FIFTY_FIVE.get()));
        let two_pi = f32::from_bits(0x40C9_0FDB);
        let ts = || TIME_STEP.get();
        let a = x(ts()).fmul_m(self.engine_speed().read()).fadd_m(self.propeller_angle().read());
        self.propeller_angle().write(f32_of(a));
        if !jne_mask(a, x(two_pi), 0x41) {
            let mut v = x(self.propeller_angle().read());
            loop {
                v = v.fsub_m(two_pi);
                if jne_mask(v, x(two_pi), 0x41) {
                    break;
                }
            }
            self.propeller_angle().write(f32_of(v));
        }
        for (fast, slow, sign) in [(0x5D0isize, 0x5D4isize, 1.0f32), (0x5D8, 0x5DC, -1.0)] {
            let fr = rd::<GPtr<u8>>(self.ptr(), fast);
            if !fr.is_null() {
                let ang = f32_of(x(sign).fmul_m(self.propeller_angle().read()).fdouble());
                set_component_rotation(self.into(), fr, 1, ang, 1);
                let at = frame_atomic(rd::<GPtr<u8>>(self.ptr(), fast));
                if !at.is_null() {
                    set_component_atomic_alpha(at, alpha as u32);
                }
            }
            let fr = rd::<GPtr<u8>>(self.ptr(), slow);
            if !fr.is_null() {
                let ang = f32_of(x(sign).fmul_m(self.propeller_angle().read()).fchs());
                set_component_rotation(self.into(), fr, 1, ang, 1);
                let at = frame_atomic(rd::<GPtr<u8>>(self.ptr(), slow));
                if !at.is_null() {
                    let a2 = 0x96i32.wrapping_sub(alpha);
                    set_component_atomic_alpha(at, (if a2 < 0 { 0 } else { a2 }) as u32);
                }
            }
        }
        if (self.model_index().read() as i16) == 0x1E4 {
            let fr: GPtr<u8> = self.boat_nodes().at(4).read().into();
            if !fr.is_null() {
                matrix_attach(m, fr.byte_add(0x10), 0);
                let mut saved = [rd::<u32>(m, 0x30), rd::<u32>(m, 0x34), rd::<u32>(m, 0x38)];
                let mut rot = [0u32; 3];
                let mut off = [0u32; 3];
                multiply_3x3(buf(&mut off), GPtr::<u8>::from(self.matrix().read()), buf(&mut saved));
                door_process(self.ptr().byte_add(0x5E0), self.into(), self.ptr().byte_add(0x610), self.ptr().byte_add(0x61C), buf(&mut off));
                let axis = self.boat_door().axis().read() as usize;
                let rp = buf(&mut rot);
                wr::<u32>(rp, 4 * axis as isize, self.boat_door().angle().read().to_bits());
                matrix_set_rotate(m, f32::from_bits(rot[0]), f32::from_bits(rot[1]), f32::from_bits(rot[2]));
                for (k, o) in [(0usize, 0x30isize), (1, 0x34), (2, 0x38)] {
                    wr::<f32>(m, o, f32_of(x(rd::<f32>(m, o)).fadd_m(f32::from_bits(saved[k]))));
                }
                matrix_update_rw(m);
            }
        }
        let model = self.model_index().read() as i16;
        if model == 0x1AE || model == 0x1C5 || model == 0x1C6 {
            let fr: GPtr<u8> = self.boat_nodes().at(1).read().into();
            if !fr.is_null() {
                set_component_rotation(self.into(), fr, 2, self.scan().read(), 1);
                if g::<u8>(0x96_914B).read() != 0 {
                    let first = get_first_object(self.boat_nodes().at(1).read().into());
                    let atomic = get_first_object(self.boat_nodes().at(1).read().into());
                    call_render_cb(rd::<u32>(first, 0x48), atomic);
                }
            }
            self.scan().write(f32_of(x(ts()).fmul_m(ONE_FIFTIETH.get()).fadd_m(self.scan().read())));
        }
        let sum = |a: isize, b: isize| f32_of(x(rd::<f32>(self.ptr(), a)).fadd_m(rd::<f32>(self.ptr(), b)));
        let (mz, my, mx) = (sum(0x4C, 0x64), sum(0x48, 0x60), sum(0x5C, 0x44));
        self.old_move_speed().x().write(mx);
        self.old_move_speed().y().write(my);
        self.old_move_speed().z().write(mz);
        let (tz, ty, tx) = (sum(0x58, 0x70), sum(0x54, 0x6C), sum(0x50, 0x68));
        self.old_turn_speed().x().write(tx);
        self.old_turn_speed().y().write(ty);
        self.old_turn_speed().z().write(tz);
        let speed = length(self.ptr().byte_add(0x44));
        for k in 0..2isize {
            let rw = self.rw_object().read();
            let rwm = if rw.is_null() { GPtr::<u8>::NULL } else { rd::<GPtr<u8>>(rw, 4).byte_add(0x10) };
            let slot = 0x628 + 4 * k;
            let frame_o = 0x5D0 + 8 * k;
            if rd::<u32>(self.ptr(), slot) == 0 {
                if !rwm.is_null() && rd::<u32>(self.ptr(), frame_o) != 0 {
                    let mut off = [0u32; 3];
                    let ltm = frame_get_ltm(rd::<GPtr<u8>>(self.ptr(), frame_o));
                    for o in [0x30isize, 0x34, 0x38] {
                        wr::<u32>(rwm, o, rd::<u32>(ltm, o));
                    }
                    rw_matrix_update(rwm);
                    let fx = create_fx_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(0x87_22CC), buf(&mut off), rwm, 0);
                    wr::<GPtr<u8>>(self.ptr(), slot, fx);
                    if !fx.is_null() {
                        fx_play(fx);
                        fx_set_local_particles(rd::<GPtr<u8>>(self.ptr(), slot), 1);
                        fx_copy_parent_matrix(rd::<GPtr<u8>>(self.ptr(), slot));
                    }
                }
                if rd::<u32>(self.ptr(), slot) == 0 {
                    continue;
                }
            }
            let fx = rd::<GPtr<u8>>(self.ptr(), slot);
            if !self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                if fx_get_play_status(fx) == 0 {
                    fx_stop(rd::<GPtr<u8>>(self.ptr(), slot));
                }
                continue;
            }
            if fx_get_play_status(fx) == 1 {
                fx_play(rd::<GPtr<u8>>(self.ptr(), slot));
            }
            let ltm = frame_get_ltm(rd::<GPtr<u8>>(self.ptr(), frame_o));
            for o in [0x30isize, 0x34, 0x38] {
                wr::<u32>(rwm, o, rd::<u32>(ltm, o));
            }
            rw_matrix_update(rwm);
            fx_set_matrix(rd::<GPtr<u8>>(self.ptr(), slot), rwm);
            let mut t = x(speed).fdouble();
            if !jp5(x(ONE.get()), t) {
                t = x(ONE.get());
            }
            fx_set_const_time(rd::<GPtr<u8>>(self.ptr(), slot), 1, f32_of(t));
        }
        do_boat_splashes(self.into(), length(self.ptr().byte_add(0x630)));
        matrix_dtor(m);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_BOAT_PRE_RENDER];
