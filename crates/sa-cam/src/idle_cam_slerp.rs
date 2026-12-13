//! WRITER-NATIVE (batch `native-18`): `CIdleCam::ProcessSlerp` (0x5179E0), reached once the player stands
//! idle long enough for the idle camera. Ported from the 1.0 US bytes; gta-reversed (`IdleCam.cpp`) as a
//! reading aid (the bytes win: the look-at position is always computed). x87 arithmetic follows the original's
//! instruction order on the `sa_math::x87::X87` model.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{g, rd, wr, x};
use sa_core::bindings::cross_product;
use sa_core::bindings::get_atan_of_xy as general_get_atan_of_xy;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::multiply3x3_vm;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use sa_core::views::Entity;

const PI: u32 = 0x4049_0FDB;
const TWO_PI: u32 = 0x40C9_0FDB;
const NEG_PI: u32 = 0xC049_0FDB;

fn atan(x_: f32, y: f32) -> X87 {
    X87::from_f64_exact(general_get_atan_of_xy(x_, y))
}

/// `(heading = atan(v.x, v.y) + pi, pitch = atan(|v.xy|, v.z))`, both rounded to f32 as the original stores them,
/// except that the second call's pitch is returned on the x87 stack (`keep_pitch`).
fn angles(v: [f32; 3]) -> (f32, X87) {
    let heading = atan(v[0], v[1]).fadd_m(f32::from_bits(PI)).to_f32();
    let r = x(v[0]).fmul_m(v[0]).fadd(x(v[1]).fmul_m(v[1])).fsqrt().to_f32();
    (heading, atan(r, v[2]))
}

/// `to` moved by 2 pi towards `from` when `to - from` leaves [-pi, pi] (ordered compares).
fn unwrap(to: X87, from: f32) -> X87 {
    let d = to.fsub_m(from);
    if !d.fcom(x(f32::from_bits(PI))).test_any(0x41) {
        to.fsub_m(f32::from_bits(TWO_PI))
    } else if !d.fcom(x(f32::from_bits(NEG_PI))).test_parity(0x05) {
        to.fadd_m(f32::from_bits(TWO_PI))
    } else {
        to
    }
}

#[hook]
impl IdleCam {
    /// `GetLookAtPositionOnTarget(target +0, &lookAt)`, replaced by the last idle position (+0x18) once the
    /// LOS counter (+0x54) reaches its limit (+0x50). Heading / pitch of `slerpFrom (+4) - camSource` and
    /// `lookAt - camSource` (camera +0x98, source +0x19C); the target angles are unwrapped by 2 pi towards
    /// the start ones. `t = (time - slerpStart (+0x34)) / duration (+0x14)`, at most 1 (ordered); `s =
    /// (sin((270 - 180 t) deg) + 1) / 2`; `outX = pitch0 + (pitch1 - pitch0) s`, `outZ = heading0 +
    /// (heading1 - heading0) s`. Returns `t` (the f32 the original keeps in its local).
    #[hook(addr = 0x5179E0, conv = thiscall, name = "CIdleCam::ProcessSlerp", this = "CIdleCam",
           expect = "A1 84 CB B7 00 DB 05 84 CB B7 00",
           route = "L2", hazards = "x87-transcendental", recs = "grove-walk",
           note = "fsin, fsqrt; GetATanOfXY x4")]
    pub fn process_slerp(self, out_x: GPtr<f32>, out_z: GPtr<f32>) -> X87 {
        let now = TIME_MS.get();
        let mut tf = X87::from_i32(now as i32);
        if (now as i32) < 0 {
            tf = tf.fadd_m(f32::from_bits(0x4F80_0000));
        }
        let begin = tf.to_f32();
        let mut look = [0f32; 3];
        self.get_look_at_position_on_target(self.target().get().ptr(), GPtr::from_raw(look.as_mut_ptr()).cast());
        if self.target_los_counter().read() >= self.target_los_framesto_reject().read() {
            look = [self.last_idle_pos().x().read(), self.last_idle_pos().y().read(), self.last_idle_pos().z().read()];
        }
        let cam = self.cam().get();
        let src = [cam.source().x().read(), cam.source().y().read(), cam.source().z().read()];
        let v1 = [
            x(self.position_to_slerp_from().x().read()).fsub_m(src[0]).to_f32(),
            x(self.position_to_slerp_from().y().read()).fsub_m(src[1]).to_f32(),
            x(self.position_to_slerp_from().z().read()).fsub_m(src[2]).to_f32(),
        ];
        let v2 = [
            x(look[0]).fsub_m(src[0]).to_f32(),
            x(look[1]).fsub_m(src[1]).to_f32(),
            x(look[2]).fsub_m(src[2]).to_f32(),
        ];
        let (a1, b1) = angles(v1);
        let b1 = b1.to_f32();
        let a2 = atan(v2[0], v2[1]).fadd_m(f32::from_bits(PI)).to_f32();
        let r2 = x(v2[1]).fmul_m(v2[1]).fadd(x(v2[0]).fmul_m(v2[0])).fsqrt().to_f32();
        let b2 = unwrap(atan(r2, v2[2]), b1);
        let a2 = unwrap(x(a2), a1);
        let tx = x(begin).fsub_m(self.time_last_target_selected().read()).fdiv_m(self.slerp_duration().read());
        let mut t = tx.to_f32();
        if !tx.fcom(x(1.0)).test_any(0x41) {
            t = 1.0;
        }
        let s = x(t)
            .fmul_m(180.0)
            .fsubr_m(270.0)
            .fmul_m(f32::from_bits(0x3C8E_FA35))
            .fsin()
            .fadd_m(1.0)
            .fmul_m(0.5);
        out_x.write(b2.fsub_m(b1).fmul(s).fadd_m(b1).to_f32());
        out_z.write(a2.fsub_m(a1).fmul(s).fadd_m(a1).to_f32());
        x(t)
    }
}

/// `void CIdleCam::ProcessFOVZoom(float slerpTime)` (0x517BF0, `ret 4`).
///
/// With a target (+0): the camera source's distance to its look-at position; a ped target in state 0x16 / 5
/// halves the nearest zoom (+0x68) and wants a zoom-in, flagging +0x78 when closer than 8; any target farther than
/// +0x48 wants a zoom-in. Once the slerp is done (`slerpTime >= 1`, ordered): a wanted zoom-in more than +0x7C after
/// the last one (+0x80) checks the line of sight (ignoring the target) when there is a target; a +0x54 counter above
/// 10 turns zoomed-in (2) into zooming-out (1); zoomed-out (3) with +0x79 clear and a clear view starts zooming in
/// (0) to the nearest zoom. Without a wanted zoom-in, zoomed-in starts zooming out to the farthest (+0x6C). A new
/// zoom records from = current FOV (+0x5C), to (+0x60), start time (+0x64). Zoomed-in stamps +0x80; flag +0x78 with
/// zoomed-in forces zooming out. Then by state: zooming in/out move +0x70 by `(sin((270 - 180 t) deg) + 1) / 2`
/// over +0x74 until within 1 degree (then zoomed in with +0x79 set / zoomed out), zoomed in/out hold the nearest /
/// farthest zoom. The camera's FOV (+0x98 -> +0xB4) = +0x70.
#[hook(addr = 0x517BF0, conv = thiscall, name = "CIdleCam::ProcessFOVZoom", this = "CIdleCam",
       expect = "A1 84 CB B7 00 DB 05 84 CB B7 00",
       route = "L2", hazards = "x87-transcendental", recs = "grove-walk",
       note = "fsin, fsqrt; reached after ~2 minutes of standing still")]
pub fn idle_cam_process_fov_zoom(this: GPtr<u8>, slerp_time: f32) {
    let idle_cam = IdleCam::from(this);
    let now = TIME_MS.get();
    let mut tf = X87::from_i32(now as i32);
    if (now as i32) < 0 {
        tf = tf.fadd_m(f32::from_bits(0x4F80_0000));
    }
    let time = tf.to_f32();
    let mut nearest = idle_cam.zoom_nearest().read();
    let mut wants = false;
    let target = GPtr::<u8>::from(idle_cam.target().read());
    let mut look = [0f32; 3];
    let lookp: GPtr<u8> = GPtr::from_raw(look.as_mut_ptr()).cast();
    if !target.is_null() {
        IdleCam::from(this).get_look_at_position_on_target(target, lookp);
        let src = GPtr::<u8>::from(idle_cam.cam().read()).byte_add(0x19C);
        let dx = x(rd::<f32>(src, 0)).fsub_m(rd::<f32>(lookp, 0));
        let dy = x(rd::<f32>(src, 4)).fsub_m(rd::<f32>(lookp, 4));
        let dz = x(rd::<f32>(src, 8)).fsub_m(rd::<f32>(lookp, 8));
        let dist = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
        let t = GPtr::<u8>::from(idle_cam.target().read());
        if Entity::from(t).info().kind().get() == 3 {
            let st = rd::<u32>(t, 0x598);
            if st == 0x16 || st == 5 {
                nearest = x(nearest).fmul_m(0.5).to_f32();
                wants = true;
                if !dist.fcom(x(8.0)).test_parity(0x05) {
                    idle_cam.force_a_zoom_out().write_raw(1);
                }
            }
        }
        if !dist.fcom(x(idle_cam.dist_start_fov_zoom().read())).test_any(0x41) {
            wants = true;
        }
    }
    if !x(slerp_time).fcom(x(1.0)).test_any(0x01) {
        let old = idle_cam.zoom_state().read() as u32;
        if wants {
            if !x(time).fsub_m(idle_cam.time_last_zoom_in().read()).fcom(x(idle_cam.time_before_new_zoom_in().read())).test_any(0x41) {
                let mut clear = 1u8;
                let t = GPtr::<u8>::from(idle_cam.target().read());
                if !t.is_null() {
                    let saved = g::<u32>(0xB7_CD68).read();
                    g::<u32>(0xB7_CD68).write(t.addr() as u32);
                    IdleCam::from(this).get_look_at_position_on_target(GPtr::<u8>::from(idle_cam.target().read()), lookp);
                    let src = GPtr::<u8>::from(idle_cam.cam().read()).byte_add(0x19C);
                    clear = world_get_is_line_of_sight_clear(src, lookp, 1, 0, 0, 1, 0, 0, 1);
                    g::<u32>(0xB7_CD68).write(saved);
                }
                if idle_cam.target_los_counter().read() > 10 && idle_cam.zoom_state().read() as u32 == 2 {
                    idle_cam.zoom_state().write(1);
                }
                if idle_cam.zoom_state().read() as u32 == 3 && idle_cam.has_zoomed_in().read_raw() == 0 && clear != 0 {
                    idle_cam.zoom_state().write(0);
                    idle_cam.zoom_to().write(nearest);
                    if old != 0 {
                        idle_cam.time_zoom_started().write(time);
                        idle_cam.zoom_from().bits().write(idle_cam.cur_fov().bits().read());
                    }
                }
            }
        } else if old == 2 {
            idle_cam.zoom_state().write(1);
            idle_cam.zoom_to().bits().write(idle_cam.zoom_farthest().bits().read());
            idle_cam.time_zoom_started().write(time);
            idle_cam.zoom_from().bits().write(idle_cam.cur_fov().bits().read());
        }
    }
    let state = idle_cam.zoom_state().read() as u32;
    if state == 2 {
        idle_cam.time_last_zoom_in().write(time);
    }
    if idle_cam.force_a_zoom_out().read_raw() != 0 && state == 2 {
        idle_cam.time_zoom_started().write(time);
        idle_cam.zoom_from().bits().write(idle_cam.cur_fov().bits().read());
        idle_cam.zoom_state().write(1);
        idle_cam.zoom_to().bits().write(idle_cam.zoom_farthest().bits().read());
    }
    let state = idle_cam.zoom_state().read() as u32;
    idle_cam.force_a_zoom_out().write_raw(0);
    let interpolate = |this: GPtr<u8>| {
        let s = x(time)
            .fsub_m(rd::<f32>(this, 0x64))
            .fdiv_m(rd::<f32>(this, 0x74))
            .fmul_m(180.0)
            .fsubr_m(270.0)
            .fmul_m(f32::from_bits(0x3C8E_FA35))
            .fsin()
            .fadd_m(1.0)
            .fmul_m(0.5);
        let v = x(rd::<f32>(this, 0x60)).fsub_m(rd::<f32>(this, 0x5C)).fmul(s).fadd_m(rd::<f32>(this, 0x5C));
        wr::<f32>(this, 0x70, v.to_f32());
    };
    match state {
        0 => {
            if x(idle_cam.cur_fov().read()).fsub_m(nearest).fabs().fcom(x(1.0)).test_parity(0x05) {
                interpolate(this);
            } else {
                idle_cam.zoom_state().write(2);
                idle_cam.has_zoomed_in().write_raw(1);
                idle_cam.cur_fov().write(nearest);
            }
        }
        1 => {
            if x(idle_cam.cur_fov().read()).fsub_m(idle_cam.zoom_farthest().read()).fabs().fcom(x(1.0)).test_parity(0x05) {
                interpolate(this);
            } else {
                let f = idle_cam.zoom_farthest().bits().read();
                idle_cam.zoom_state().write(3);
                idle_cam.cur_fov().bits().write(f);
            }
        }
        2 => idle_cam.cur_fov().write(nearest),
        3 => idle_cam.cur_fov().bits().write(idle_cam.zoom_farthest().bits().read()),
        _ => {}
    }
    idle_cam.cam().get().fov().bits().write(idle_cam.cur_fov().bits().read());
}

use sa_core::field::copy3;
use crate::views::{HandShaker, IdleCam};
use sa_core::view::View;
use crate::data::UNKNOWN_B6ECA8;
use sa_core::timer::TIME_MS;

/// `front.x = front.y = 0.0001` when both are exactly 0 (`fcomp 0; test ah, 0x44; jp`).
fn nudge_vertical_front(front: GPtr<u8>) {
    if !x(rd::<f32>(front, 0)).fcom(x(0.0)).test_parity(0x44) && !x(rd::<f32>(front, 4)).fcom(x(0.0)).test_parity(0x44) {
        wr::<u32>(front, 0, 0x38D1_B717);
        wr::<u32>(front, 4, 0x38D1_B717);
    }
}

/// `right = normalise(front x up)` (through a temporary), `up = right x front`.
fn reorthogonalise(front: GPtr<u8>, up: GPtr<u8>, right: GPtr<u8>, tmp: GPtr<u8>) {
    copy3(right, cross_product(tmp, front, up));
    vector_normalise(right.cast::<[f32;3]>());
    copy3(up, cross_product(tmp, right, front));
}

#[hook]
impl IdleCam {
    /// The camera (+0x98) front +0x190 = `(-(cos y cos x), -(sin y cos x), sin x)` normalised; the last
    /// idle position +0x18 = front + source (+0x19C). `gHandShaker[0].Process(shake * +0x88)`; the front
    /// goes through its result matrix (`Multiply3x3`), up +0x1B4 = `(sin a, 0, cos a)` with `a = shaker
    /// angle z * +0x88 * shake`; right = normalise(front x up), up = right x front; a front with x and y
    /// exactly 0 gets 0.0001 each; right / up again. Then up is reset to (0, 0, 1), the front normalised,
    /// and the nudge and the right / up pass repeated. The original keeps `a` in its angleY argument slot.
    #[hook(addr = 0x50E760, conv = thiscall, name = "CIdleCam::FinaliseIdleCamera", this = "CIdleCam",
           expect = "83 EC 24 D9 44 24 28",
           route = "L2", hazards = "x87-transcendental,stack-residue", recs = "grove-walk",
           note = "fsin / fcos; reached once the idle camera runs")]
    pub fn finalise_idle_camera(self, ax: f32, ay: f32, shake: f32) {
        let cam = self.cam().get();
        let front = cam.front();
        let up = cam.up();
        let cx = x(ax).fcos();
        front.x().write(x(ay).fcos().fmul(cx).fchs().to_f32());
        front.y().write(x(ay).fsin().fmul(cx).fchs().to_f32());
        front.z().write(x(ax).fsin().to_f32());
        vector_normalise(front.ptr().cast::<[f32;3]>());
        let cam = self.cam().get();
        let f = |o: isize| rd::<f32>(cam.ptr(), o);
        self.last_idle_pos().x().write(x(f(0x190)).fadd_m(f(0x19C)).to_f32());
        self.last_idle_pos().y().write(x(f(0x1A0)).fadd_m(f(0x194)).to_f32());
        self.last_idle_pos().z().write(x(f(0x1A4)).fadd_m(f(0x198)).to_f32());
        crate::handshaker::G_HAND_SHAKER.place::<HandShaker>().process(x(shake).fmul_m(self.degree_shake_idle_cam().read()).to_f32());
        let a = x(UNKNOWN_B6ECA8.get()).fmul_m(self.degree_shake_idle_cam().read()).fmul_m(shake).to_f32();
        let mut buf = [0u32; 9];
        let right: GPtr<u8> = GPtr::from_raw(buf.as_mut_ptr()).cast();
        let tmp = right.byte_add(12);
        let out = right.byte_add(24);
        let r = multiply3x3_vm(out, front.ptr(), GPtr::from_addr(0xB6_ECDC));
        copy3(front.ptr(), r);
        up.x().write(x(a).fsin().to_f32());
        up.y().write(0.0);
        up.z().write(x(a).fcos().to_f32());
        copy3(right, cross_product(tmp, front.into(), up.into()));
        vector_normalise(right.cast::<[f32;3]>());
        copy3(up.ptr(), cross_product(tmp, right, front.ptr()));
        nudge_vertical_front(front.ptr());
        reorthogonalise(front.into(), up.into(), right, tmp);
        up.x().write(0.0);
        up.y().write(0.0);
        up.z().write(f32::from_bits(0x3F80_0000));
        vector_normalise(front.ptr().cast::<[f32;3]>());
        nudge_vertical_front(front.ptr());
        reorthogonalise(front.into(), up.into(), right, tmp);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_IDLE_CAM_PROCESS_SLERP, HOOK_IDLE_CAM_PROCESS_FOV_ZOOM, HOOK_IDLE_CAM_FINALISE_IDLE_CAMERA];
