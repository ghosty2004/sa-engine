//! FRONTIER-2 turn 11, lane B (batch `frontier2-b24`): `CWeapon::DoTankDoomAiming` (0x73D1E0), the aim correction of
//! the tank cannon and the fixed vehicle guns. Ported from the 1.0 US bytes with docs/re/specs/WEAPON/CWeapon.md as
//! reading aid (gta-reversed has no body). Unverified (docs/verify/HOWTO.md).

use sa_core::views::Physical;
use sa_core::views::Matrix;
use sa_stream::views::BaseModelInfo;
use sa_core::view::View;
use sa_core::views::Vector;
use sa_core::views::PhysicalFlags;
use sa_core::abi::HookReg;
use sa_core::field::{gf, rd};
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::fpu::{f32_of, ge_or_nan, gt, lt, x};

use sa_world::bindings::{dist_to_line, find_objects_in_range, placeable_get_matrix};
use sa_world::world::common::entity_pos;
use sa_world::world::hand_object::model_info;

/// 0.0 (0x858B50), 3.0 (0x858B3C), 9000.0 (0x872C30), 0.3 (0x858C24).
const K_ZERO: usize = 0x85_8B50;
const K_THREE: usize = 0x85_8B3C;
const K_LIMIT: usize = 0x87_2C30;
const K_LIFT: usize = 0x85_8C24;

/// `CWeapon::DoTankDoomAiming(CEntity* vehicle, CEntity* owner, CVector* start, CVector* end)` (0x73D1E0, cdecl,
/// plain `ret`; entry `nop; jmp 0x40A181`, the frame set-up detour).
///
/// `d = end - start` (each stored f32; the y difference stays unrounded on the stack for the range). The vehicles
/// within `sqrt((dz*dz + dy*dy) + dx*dx)` of `start` (2D, at most 15) are the candidates; `dzn = (e.z - s.z) /
/// sqrt(...)` of the stored differences. A candidate other than `vehicle` / `owner`, not a train (status 6 / 7) and
/// not a scorched vehicle (type 2 with +0x40 bit 29) is measured against `vehicle` (both matrices through the inlined
/// `GetMatrix`): `d2` the 2D distance, `az = |V.z - (d2 * dzn + C.z)|` (both f32); it passes when `az * 3 < d2`, its
/// col model's bounding radius times 3 is above `DistToLine(start2D, end2D, its position2D)` and `sqrt(az*az + d2*d2)`
/// is below the closest so far (10000). With one closer than 9000, `end.z = (|end - start|2D / |T - start|2D) *
/// ((T.z + 0.3) - s.z) + s.z` (T its position; the only write).
#[hook(addr = 0x73D1E0, conv = cdecl, name = "CWeapon::DoTankDoomAiming", expect = "90 E9 9B CF CC FF",
       route = "L2", hazards = "none",
       note = "may allocate the vehicle's / candidates' matrices (inlined GetMatrix)")]
pub fn do_tank_doom_aiming(vehicle: GPtr<u8>, owner: GPtr<u8>, start: Vector, end: Vector) {
    let (sx, sy, sz) = (start.x().read(), start.y().read(), start.z().read());
    let (ex, ey, ez) = (end.x().read(), end.y().read(), end.z().read());
    let dx = f32_of(x(ex).fsub_m(sx));
    let dy_x = x(ey).fsub_m(sy);
    let dy = f32_of(dy_x);
    let dz = f32_of(x(ez).fsub_m(sz));
    let mut s2 = [sx, sy, 0.0f32];
    let mut e2 = [ex, ey, 0.0f32];
    let r = f32_of(x(dz).fmul_m(dz).fadd(dy_x.fmul(dy_x)).fadd(x(dx).fmul_m(dx)).fsqrt());
    let mut count: i16 = 0;
    let mut list = [0u32; 15];
    find_objects_in_range(
        start.ptr(),
        r,
        1,
        GPtr::from_raw(&mut count as *mut i16).cast(),
        15,
        GPtr::from_raw(list.as_mut_ptr()).cast(),
        0,
        1,
        0,
        0,
        0,
    );
    let len = x(dz).fmul_m(dz).fadd(x(dy).fmul_m(dy)).fadd(x(dx).fmul_m(dx)).fsqrt();
    let dzn = f32_of(x(end.z().read()).fsub_m(start.z().read()).fdiv(len));
    let mut closest = 10000.0f32;
    let mut best: u32 = 0;
    if count <= 0 {
        return;
    }
    let mut i: u32 = 0;
    loop {
        let c: Physical = Physical::from(GPtr::<u8>::from_addr(list[i as i16 as usize] as usize));
        let status = c.info().ptr().cast::<u8>().read();
        let skip = c == vehicle
            || c == owner
            || status >> 3 == 6
            || status >> 3 == 7
            || (status & 7 == 2 && c.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED));
        if !skip {
            let vm = Matrix::from(placeable_get_matrix(vehicle));
            let cm = Matrix::from(placeable_get_matrix(c.ptr()));
            let ddx = x(vm.pos().x().read()).fsub_m(cm.pos().x().read());
            let ddy = x(vm.pos().y().read()).fsub_m(cm.pos().y().read());
            let d2 = f32_of(ddx.fmul(ddx).fadd(ddy.fmul(ddy)).fsqrt());
            let h = f32_of(x(d2).fmul_m(dzn));
            let v = x(h).fadd_m(cm.pos().z().read()).fsubr_m(vm.pos().z().read());
            let az = if ge_or_nan(v, x(gf(K_ZERO))) { f32_of(v) } else { f32_of(v.fchs()) };
            if lt(x(az).fmul_m(gf(K_THREE)), x(d2)) {
                let p = Vector::from(entity_pos(c.ptr()));
                let mut pc = [p.x().read(), p.y().read(), 0.0f32];
                let col = BaseModelInfo::from(model_info((c.model_index().read() as i16) as i32)).col_model().read();
                let rad = rd::<f32>(col.into(), 0x24);
                let dl = dist_to_line(
                    GPtr::from_raw(s2.as_mut_ptr()).cast(),
                    GPtr::from_raw(e2.as_mut_ptr()).cast(),
                    GPtr::from_raw(pc.as_mut_ptr()).cast(),
                );
                if gt(x(rad).fmul_m(gf(K_THREE)), dl) {
                    let d = x(az).fmul_m(az).fadd(x(d2).fmul_m(d2)).fsqrt();
                    if lt(d, x(closest)) {
                        closest = f32_of(d);
                        best = i;
                    }
                }
            }
        }
        i = i.wrapping_add(1);
        if (i as i16) >= count {
            break;
        }
    }
    if ge_or_nan(x(closest), x(gf(K_LIMIT))) {
        return;
    }
    let t: GPtr<u8> = GPtr::from_addr(list[best as i16 as usize] as usize);
    let dyl = x(end.y().read()).fsub_m(start.y().read());
    let dxl = x(end.x().read()).fsub_m(start.x().read());
    let l = dxl.fmul(dxl).fadd(dyl.fmul(dyl)).fsqrt();
    let tp = Vector::from(entity_pos(t));
    let s0 = start.x().read();
    let s1 = start.y().read();
    let ty = x(tp.y().read()).fsub_m(s1);
    let tx = x(tp.x().read()).fsub_m(s0);
    let dd = ty.fmul(ty).fadd(tx.fmul(tx)).fsqrt();
    let hz = x(tp.z().read()).fadd_m(gf(K_LIFT)).fsub_m(start.z().read());
    let z = l.fdiv(dd).fmul(hz).fadd_m(start.z().read());
    end.z().write(f32_of(z));
}

pub const HOOKS: &[HookReg] = &[HOOK_DO_TANK_DOOM_AIMING];
