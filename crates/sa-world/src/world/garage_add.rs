//! `CGarages::AddOne` (0x4471E0), ported from the 1.0 US bytes (gta-reversed only has a `plugin::Call` stub).

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::Field;
use sa_core::views::Vector2D;
use sa_math::x87::X87;

use super::garages::{garage, NUM_GARAGES};
use crate::views::GarageFlags;
use sa_core::bindings::crt_strncpy;

/// `fld a; fcomp b; test ah, 5; jp`: a when a < b, else b (also for NaN).
fn lt_pick(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}
/// `test ah, 0x41; jne`: a when a > b, else b (also for NaN).
fn gt_pick(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Normalises the 2D direction (`fsqrt` of the squares' sum stored as its length; the first component divided by
/// the register value, the second by the stored length).
fn normalise(dir: Vector2D, len: Field<f32>) {
    let (dx, dy) = (X87::from_f32(dir.x().read()), X87::from_f32(dir.y().read()));
    let l = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt();
    len.write(l.to_f32());
    dir.x().write(X87::from_f32(dir.x().read()).fdiv(l).to_f32());
    dir.y().write(X87::from_f32(dir.y().read()).fdiv_m(len.read()).to_f32());
}

/// `CGarages::AddOne(x1, y1, z1, frontX, frontY, x2, y2, z2, type, unused, name, flags)` (0x4471E0):
/// fills garage `NumGarages` (its bounding rectangle from the four corners base, front, side and front
/// + side - base, each min / max in the original's comparison order) and returns its index, then
/// `NumGarages + 1`.
#[hook(addr = 0x4471E0, conv = cdecl, name = "CGarages::AddOne", expect = "51 D9 44 24 08 D8 5C 24 14 DF",
       route = "L2", hazards = "none", recs = "new-game")]
#[allow(clippy::too_many_arguments)]
pub fn add_one(
    x1: f32,
    y1: f32,
    z1: f32,
    front_x: f32,
    front_y: f32,
    x2: f32,
    y2: f32,
    z2: u32,
    ty: u32,
    _unused: u32,
    name: GPtr<u8>,
    flags: u32,
) -> u32 {
    let idx = NUM_GARAGES.get();
    let garage = garage(idx as i32);
    let t = X87::from_f32(front_x).fadd_m(x2).fsub_m(x1).to_f32();
    garage.min_x().write(lt_pick(lt_pick(lt_pick(x1, front_x), x2), t));
    garage.max_x().write(gt_pick(gt_pick(gt_pick(x1, front_x), x2), t));
    let t = X87::from_f32(front_y).fadd_m(y2).fsub_m(y1).to_f32();
    garage.min_y().write(lt_pick(lt_pick(lt_pick(y1, front_y), y2), t));
    garage.max_y().write(gt_pick(gt_pick(gt_pick(y1, front_y), y2), t));
    garage.base().x().write(x1);
    garage.base().y().write(y1);
    garage.base().z().write(z1);
    garage.front().x().write(X87::from_f32(front_x).fsub_m(x1).to_f32());
    garage.front().y().write(X87::from_f32(front_y).fsub_m(y1).to_f32());
    garage.side().x().write(X87::from_f32(x2).fsub_m(x1).to_f32());
    garage.side().y().write(X87::from_f32(y2).fsub_m(y1).to_f32());
    // the top z travels as raw bits
    garage.top_z().write(f32::from_bits(z2));
    normalise(garage.front(), garage.front_length());
    normalise(garage.side(), garage.side_length());
    garage.kind().write(ty as u8);
    garage.original_kind().write(ty as u8);
    crt_strncpy(garage.name().ptr(), name, 7);
    let set = |f: GarageFlags, bit: GarageFlags, on: bool| if on { f | bit } else { f - bit };
    let mut f = garage.flags().read();
    f = set(f, GarageFlags::DOOR_OPENS_UP, flags & 1 != 0);
    garage.flags().write(f);
    f = set(f, GarageFlags::DOOR_GOES_IN, flags & 2 != 0);
    garage.flags().write(f);
    let f = garage.flags().read();
    garage.flags().write(set(f, GarageFlags::CAMERA_FOLLOWS_PLAYER, flags & 4 != 0));
    NUM_GARAGES.set(idx + 1);
    idx
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_ADD_ONE];
