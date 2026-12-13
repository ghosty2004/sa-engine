//! `CCarEnterExit::IsPlayerToQuitCarEnter`, the
//! test that lets the player abort getting into a car. Ported from the 1.0 US bytes; gta-reversed as
//! a reading aid (the bytes win).

use sa_core::rdata::{ONE_OVER_128, TWO_TO_THE_32};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{rd, x, xi};

use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::pad_get_ped_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down;
use sa_world::bindings::pad_melee_attack_just_down;
use sa_core::bindings::general_get_radian_angle_between_points as get_radian_angle_between_points;
use sa_world::views::Vehicle;
use sa_input::views::Pad;
use sa_core::views::MatrixLink;
use sa_pop::globals::CAM_ORIENTATION;
orig! {
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

const PI: u32 = 0x4049_0FDB;
const TWO_PI: u32 = 0x40C9_0FDB;
const HALF_PI: u32 = 0x3FC9_0FDB;

use sa_math::fpu::fbits as f;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_world::views::Ped;
/// The task kinds the test applies to: `Some(melee)` (melee = the attack button quits instead of
/// the stick timeout), `None` for any other task.
fn kind(t: i32) -> Option<bool> {
    match t {
        203 | 208 | 0x321 | 0x325 | 0x327 | 0x328 | 0x32C | 0x330 | 0x33D => Some(false),
        704 | 0x322..=0x324 | 0x331 | 0x334 => Some(true),
        _ => None,
    }
}

#[hook(addr = 0x64F240, conv = cdecl, name = "CCarEnterExit::IsPlayerToQuitCarEnter",
       expect = "83 EC 08 53 55",
       route = "L2", hazards = "x87-transcendental",
       note = "fpatan/fsqrt; the original keeps the angle and the stick values in its argument slots")]
pub fn is_player_to_quit_car_enter(ped: Ped, veh: GPtr<u8>, start: u32, task: GPtr<u8>) -> u8 {
    let vehicle = Vehicle::from(veh);
    let pad = get_pad_from_player(ped.into());
    let mut a = ped.current_rotation().read();
    let mut melee = false;
    let k = if task.is_null() { None } else { kind(v_task_type(task)) };
    {
        if let Some(m) = k {
            melee = m;
            let mm = GPtr::<u8>::from(vehicle.matrix().read());
            let vp = if mm.is_null() { veh.byte_add(4) } else { mm.byte_add(0x30) };
            let pm = ped.matrix().get();
            let pp = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
            let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(vp, 0));
            let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(vp, 4));
            let dz = x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(vp, 8));
            let dot = dz.fmul_m(MatrixLink::from(mm).right().z().read()).fadd(dy.fmul_m(MatrixLink::from(mm).right().y().read())).fadd(dx.fmul_m(MatrixLink::from(mm).right().x().read()));
            let heading = if mm.is_null() {
                x(vehicle.placement().heading().read())
            } else {
                x(MatrixLink::from(mm).forward().x().read()).fchs().fpatan(x(MatrixLink::from(mm).forward().y().read()))
            };
            a = if !dot.fcom(x(0.0)).test_any(0x41) {
                heading.fadd_m(f(HALF_PI)).to_f32()
            } else {
                heading.fsub_m(f(HALF_PI)).to_f32()
            };
            // up.z < 0: + pi, and one 2pi reduction when above pi; then (both cases) one more
            // reduction above pi, which skips the low wrap
            let mut wrap_low = true;
            if !x(MatrixLink::from(mm).up().z().read()).fcom(x(0.0)).test_parity(0x05) {
                let v = x(a).fadd_m(f(PI));
                a = v.to_f32();
                if !v.fcom(x(f(PI))).test_any(0x41) {
                    a = x(a).fsub_m(f(TWO_PI)).to_f32();
                    if !x(a).fcom(x(f(PI))).test_any(0x41) {
                        a = x(a).fsub_m(f(TWO_PI)).to_f32();
                        wrap_low = false;
                    }
                }
            } else if !x(a).fcom(x(f(PI))).test_any(0x41) {
                a = x(a).fsub_m(f(TWO_PI)).to_f32();
                wrap_low = false;
            }
            if wrap_low && !x(a).fcom(x(f(0xC049_0FDB))).test_parity(0x05) {
                // jp not taken: below -pi
                a = x(a).fadd_m(f(TWO_PI)).to_f32();
            }
        }
    }
    if vehicle.fire().bits().read() != 0 {
        return 1;
    }
    if Pad::from(pad).disable_player_controls().read().bits() != 0 {
        return 0;
    }
    if melee {
        if pad_melee_attack_just_down(pad, 0) != 0 {
            return 1;
        }
    } else {
        let dt = TIME_MS.get().wrapping_sub(start);
        let mut df = xi(dt as i32);
        if (dt as i32) < 0 {
            df = df.fadd_m(TWO_TO_THE_32.get());
        }
        if df.fcom(x(500.0)).test_any(0x41) {
            return 0;
        }
    }
    let ud = xi(i32::from(pad_get_ped_walk_up_down(pad))).to_f32();
    let lr = xi(i32::from(pad_get_ped_walk_left_right(pad))).to_f32();
    let mut ang = X87::from_f64_exact(get_radian_angle_between_points(0.0, 0.0, x(lr).fchs().to_f32(), ud).to_f64())
        .fsub_m(CAM_ORIENTATION.get());
    let mag = x(ud).fmul_m(ud).fadd(x(lr).fmul_m(lr)).fsqrt().fmul_m(ONE_OVER_128.get());
    if !ang.fcom(x(a).fadd_m(f(PI))).test_any(0x41) {
        ang = ang.fsub_m(f(TWO_PI));
    } else if !ang.fcom(x(a).fsub_m(f(PI))).test_parity(0x05) {
        ang = ang.fadd_m(f(TWO_PI));
    }
    if mag.fcom(x(0.75)).test_any(0x41) {
        return 0;
    }
    u8::from(!ang.fsub_m(a).fabs().fcom(x(f(0x3F49_0FDB))).test_any(0x41))
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_IS_PLAYER_TO_QUIT_CAR_ENTER];
