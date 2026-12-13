//! `CDoor` and `CBouncingPanel`. Ported from the 1.0 US
//! bytes; gta-reversed and docs/re/specs/VEH as reading aids.
//!
//! `CDoor` (0x18): +0 open angle, +4 closed angle, +8 dirn (low nibble: direction 0..5), +0xA axis,
//! +0xB state, +0xC angle, +0x10 previous angle, +0x14 angular velocity.

use sa_core::rdata::{ONE_OVER_32767, THREE_QUARTERS};
use crate::views::{BouncingPanel, Door};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use sa_math::x87::X87;

use crate::common::{g, jne_mask, jp5, rd, wr, x, xi};

pub use sa_core::bindings::cross_product;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_update_rw;
pub use sa_world::bindings::matrix_copy_ctor;
pub use sa_core::bindings::matrix_ctor_rw;
pub use sa_world::bindings::multiply3x3 as multiply3x3_mv;
pub use sa_world::bindings::multiply3x3_vm;
pub use sa_world::bindings::physical_get_speed;

use sa_pop::carctrl3::time_step;
use sa_core::field::gf as k;
use sa_core::view::View;
use sa_world::views::Vehicle;
use sa_world::world::common::CAMERA_WIDE_SCREEN_ON;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::MINUS_FOUR_FIFTHS;
use sa_core::rdata::MINUS_NINE_TENTHS;
use sa_core::rdata::MINUS_TWO_FIFTHS;
use sa_core::rdata::ONE_OVER_125;
use crate::rdata::ZERO_POINT_0016000001;
use sa_core::rdata::ONE_THOUSANDTH_AT_872304;
use sa_core::rdata::ZERO_POINT_97;
use sa_core::rdata::ZERO_POINT_98_AT_872310;
use sa_core::rdata::ZERO_POINT_92_AT_872314;
use sa_core::rdata::ZERO_POINT_97_AT_872318;
use sa_core::rdata::ZERO_POINT_98_AT_87231C;
use sa_core::rdata::ZERO_POINT_95_AT_872320;
use sa_core::rdata::THREE_FIFTIETHS;
use sa_core::rdata::ZERO_POINT_025_AT_872328;
use sa_core::rdata::ZERO_AT_87232C;
use sa_core::rdata::ONE_FIFTIETH_AT_872330;
use sa_core::rdata::ONE_TWENTIETH_AT_872334;
use sa_core::rdata::ONE_HUNDREDTH_AT_872338;
use sa_core::rdata::ONE_TENTH_AT_87233C;

/// Clears the sign bit (of a NaN too).
fn fabs(v: X87) -> X87 {
    X87::from_f64_exact(f64::from_bits(v.to_f64().to_bits() & !(1 << 63)))
}

/// A stack `CVector` handed to original code.
fn vec_ptr(v: &mut [f32; 3]) -> GPtr<u8> {
    GPtr::from_raw(v as *mut [f32; 3]).cast()
}

/// Acceleration `a = GetSpeed(offset) - (oldTurn x offset + oldMove)` (the old velocity's x and y
/// stored as f32, z at register precision); a `CMatrix` copy of the vehicle matrix is built and
/// destroyed unused; the direction is the matrix's right/forward/up row (dirn 0..2) or its negation
/// (3..5). `ang` = (a x dir).x for axis 0, .z for axis 2; for any other axis the stack slot still
/// holds the old velocity's y, which is used (kept). limit = `(rand() * [0x858C7C] * 0.75 + 0.75) *
/// 0.1`; returns `ang > limit` when `openAngle >= closedAngle` (or unordered), else `-limit > ang`.
/// Only AL is defined. Deviation: a dirn nibble above 5 leaves the original's direction
/// uninitialised (stack garbage); this uses (0, 0, 0).
#[hook(addr = 0x6F4540, conv = thiscall, name = "CDoor::ProcessImpact", expect = "6A FF 68 48 8A 84 00", this = "CDoor")]
pub fn process_impact(
    door: Door, veh: Vehicle,
    old_move: GPtr<u8>,
    old_turn: GPtr<u8>,
    offset: GPtr<u8>) -> u8 {
    let mut vel = [0f32; 3];
    physical_get_speed(veh.into(), GPtr::<u8>::cast::<sa_math::vector::CVector>(vec_ptr(&mut vel)), sa_math::vector::CVector::new(f32::from_bits(rd::<u32>(offset, 0)), f32::from_bits(rd::<u32>(offset, 4)), f32::from_bits(rd::<u32>(offset, 8))));
    let mut c = [0f32; 3];
    let cp = cross_product(vec_ptr(&mut c), old_turn, offset);
    let oz = x(rd::<f32>(cp, 8)).fadd_m(rd::<f32>(old_move, 8));
    let oy = x(rd::<f32>(cp, 4)).fadd_m(rd::<f32>(old_move, 4)).to_f32();
    let ox = x(rd::<f32>(old_move, 0)).fadd_m(rd::<f32>(cp, 0)).to_f32();
    let mut acc = [
        x(vel[0]).fsub_m(ox).to_f32(),
        x(vel[1]).fsub_m(oy).to_f32(),
        oz.fsubr_m(vel[2]).to_f32(),
    ];
    let m = veh.matrix().get();
    let mut mat = [0u32; 0x12];
    let mp = GPtr::from_raw(&raw mut mat).cast::<u8>();
    matrix_copy_ctor(mp, m.into());

    let mut dir = [0f32; 3];
    let dirn = rd::<u8>(door.ptr(), 8) & 0xF;
    if dirn <= 5 {
        let row = isize::from(dirn % 3) * 0x10;
        for (k, d) in dir.iter_mut().enumerate() {
            let v = rd::<f32>(m.ptr(), row + 4 * k as isize);
            *d = if dirn >= 3 { x(v).fchs().to_f32() } else { v };
        }
    }
    let ang = match door.axis().read() {
        0 => {
            let mut o = [0f32; 3];
            let r = cross_product(vec_ptr(&mut o), vec_ptr(&mut acc), vec_ptr(&mut dir));
            rd::<f32>(r, 0)
        }
        2 => {
            let mut o = [0f32; 3];
            let r = cross_product(vec_ptr(&mut o), vec_ptr(&mut acc), vec_ptr(&mut dir));
            rd::<f32>(r, 8)
        }
        _ => oy,
    };

    let r = crate::common::rand_at(0x6F46F1);
    let k75 = THREE_QUARTERS.get();
    let limit = xi(r)
        .fmul_m(ONE_OVER_32767.get())
        .fmul_m(k75)
        .fadd_m(k75)
        .fmul_m(g::<f32>(0x8D3968).read());
    let open_lt_closed = !x(door.open_angle().read())
        .fcom(x(door.closed_angle().read()))
        .test_parity(0x05);
    let c = if open_lt_closed {
        limit.fchs().fcom(x(ang))
    } else {
        x(ang).fcom(limit)
    };
    matrix_dtor(mp);
    u8::from(!c.test_any(0x41))
}

/// The unit direction (dirn 0..5 = +x, +y, +z, -x, -y, -z; zero above 5) is rotated by the angle
/// (sin/cos stored as f32): axis 0 -> `(dx, cs*dy - sn*dz, cs*dz + sn*dy)`, `ang = (acc x dir).x`;
/// axis 2 -> `(cs*dx - sn*dy, cs*dy + sn*dx, dz)`, `ang = (acc x dir).z`; any other axis: `ang =
/// sin(angle)` (kept). Angular velocity: with dirn bit 6 `+= rate * ang` (rate 0 in widescreen or
/// for an automobile without contact wheels, else 0.025) then `*= pow(t, timeStep)` (t 0.95 / 0.98
/// by the same test) and `-= timeStep * angle * 0.06`; otherwise `+= ang` when `|ang|` or
/// `|angVel|` > 0.001, then the damping (bikes 0.98, model 0x220 `0.92 * v - timeStep * angle *
/// 0.01`, dirn bit 5 0.97, else 0.97). `angle += angVel`; state 0 unless dirn bit 7; at the open
/// limit angle = open, angVel *= -0.8, state 1; at the closed limit angle = closed and either (dirn
/// bit 4, not bit 7, |angVel| > 0.1) angVel 0, state 4 and true, or angVel *= (bit 5 ? -0.9 :
/// -0.4), state 2. Returns false otherwise. Only AL is defined (`ax-al-return`).
///
/// The .HOODLUM chunk 0x407DD5 is `push ecx; pushf; clc; mov ecx, [0x1560894]; sbb ecx, [0x66D4C0];
/// popf; xchg [esp], ecx; jmp 0x6F4047`: it pushes `0xD9C72A11 - 0xD9429FE9 - 0 = 0x848A28` (the
/// SEH handler `mov eax, 0x8A18A4; jmp __CxxFrameHandler`) with ECX and the flags preserved, i.e.
/// the usual `push -1; push handler` SEH prologue (decoded by hand, the operands measured unchanged
/// at run time under Wine: platform.md §18). The protection code at 0x4072EE (`sbb edi,
/// [0x6F4043]`) reads the entry bytes as a key: a keycell reader in sa-hook keeps it reading the
/// original dword.
#[hook(addr = 0x6F4040, conv = thiscall, name = "CDoor::Process", expect = "6A FF E9 8E 3D D1 FF", this = "CDoor",
       route = "L2", hazards = "x87-transcendental,ax-al-return,entry-protection-read",
       recs = "driving,grove-walk")]
pub fn process(
    door: Door,
    veh: GPtr<u8>,
    old_move: GPtr<u8>,
    old_turn: GPtr<u8>,
    offset: GPtr<u8>,
) -> u8 {
    let vehicle = Vehicle::from(veh);
    let mut vel = [0f32; 3];
    physical_get_speed(veh, GPtr::<u8>::cast::<sa_math::vector::CVector>(vec_ptr(&mut vel)), sa_math::vector::CVector::new(f32::from_bits(rd::<u32>(offset, 0)), f32::from_bits(rd::<u32>(offset, 4)), f32::from_bits(rd::<u32>(offset, 8))));
    let mut c = [0f32; 3];
    let cp = cross_product(vec_ptr(&mut c), old_turn, offset);
    let oz = x(rd::<f32>(cp, 8)).fadd_m(rd::<f32>(old_move, 8));
    let oy = x(rd::<f32>(cp, 4)).fadd_m(rd::<f32>(old_move, 4)).to_f32();
    let dirn = rd::<u8>(door.ptr(), 8);
    let ox = x(rd::<f32>(cp, 0)).fadd_m(rd::<f32>(old_move, 0)).to_f32();
    let az = oz.fsubr_m(vel[2]);
    let ay = x(vel[1]).fsub_m(oy).to_f32();
    let ax = x(vel[0]).fsub_m(ox).to_f32();
    let grav = x(time_step()).fmul_m(if dirn & 0x20 != 0 {
        ZERO_POINT_0016000001.get()
    } else {
        ONE_OVER_125.get()
    });
    let mut acc = [ax, ay, grav.fadd(az).to_f32()];
    let mut mat = [0u32; 0x12];
    let mp = GPtr::from_raw(&raw mut mat).cast::<u8>();
    matrix_copy_ctor(mp, GPtr::<u8>::from(vehicle.matrix().read()));
    let mut tmp = [0f32; 3];
    let r = multiply3x3_vm(vec_ptr(&mut tmp), vec_ptr(&mut acc), mp);
    acc = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];

    let mut dir = [0f32; 3];
    match dirn & 0xF {
        0 => dir[0] = 1.0,
        1 => dir[1] = 1.0,
        2 => dir[2] = 1.0,
        3 => dir[0] = -1.0,
        4 => dir[1] = -1.0,
        5 => dir[2] = -1.0,
        _ => {}
    }
    let angle = door.angle().read();
    let sn = x(angle).fsin().to_f32();
    let cs = x(angle).fcos().to_f32();
    let ang = match door.axis().read() {
        0 => {
            let p = x(cs).fmul_m(dir[2]).fadd(x(sn).fmul_m(dir[1]));
            let q = x(cs).fmul_m(dir[1]).fsub(x(sn).fmul_m(dir[2]));
            dir[1] = q.to_f32();
            dir[2] = p.to_f32();
            let mut o = [0f32; 3];
            let r = cross_product(vec_ptr(&mut o), vec_ptr(&mut acc), vec_ptr(&mut dir));
            x(rd::<f32>(r, 0))
        }
        2 => {
            let p = x(cs).fmul_m(dir[1]).fadd(x(sn).fmul_m(dir[0]));
            let q = x(cs).fmul_m(dir[0]).fsub(x(sn).fmul_m(dir[1]));
            dir[0] = q.to_f32();
            dir[1] = p.to_f32();
            let mut o = [0f32; 3];
            let r = cross_product(vec_ptr(&mut o), vec_ptr(&mut acc), vec_ptr(&mut dir));
            x(rd::<f32>(r, 8))
        }
        _ => x(sn),
    };

    let flags = door.dirn().read();
    let chassis = flags & 0x40 != 0;
    // widescreen, or an automobile (type 0) without contact wheels
    let slow = || CAMERA_WIDE_SCREEN_ON.get() != 0 || (vehicle.kind().raw().read() as u32 == 0 && rd::<u8>(veh, 0x960) == 0);
    if chassis {
        let rate = if slow() { ZERO_AT_87232C.get() } else { ZERO_POINT_025_AT_872328.get() };
        door.ang_vel().write(x(rate).fmul(ang).fadd_m(door.ang_vel().read()).to_f32(),);
    } else if !jne_mask(fabs(ang), x(ONE_THOUSANDTH_AT_872304.get()), 0x41)
        || !jne_mask(fabs(x(door.ang_vel().read())), x(ONE_THOUSANDTH_AT_872304.get()), 0x41)
    {
        door.ang_vel().write(ang.fadd_m(door.ang_vel().read()).to_f32());
    }

    if chassis {
        let t = if slow() { ZERO_POINT_95_AT_872320.get() } else { ZERO_POINT_98_AT_87231C.get() };
        let p = X87::from_f64_exact(sa_core::orig::x87_binary(
            0x822130,
            x(t).to_f64(),
            x(time_step()).to_f64(),
        ));
        let v = p.fmul_m(door.ang_vel().read());
        door.ang_vel().write(v.to_f32());
        let d = x(time_step()).fmul_m(door.angle().read()).fmul_m(THREE_FIFTIETHS.get());
        door.ang_vel().write(v.fsub(d).to_f32());
    } else if vehicle.kind().raw().read() as u32 == 5 {
        door.ang_vel().write(x(ZERO_POINT_98_AT_872310.get()).fmul_m(door.ang_vel().read()).to_f32());
    } else if vehicle.model_index().read() == 0x220 {
        let v = x(ZERO_POINT_92_AT_872314.get()).fmul_m(door.ang_vel().read());
        door.ang_vel().write(v.to_f32());
        let d = x(time_step()).fmul_m(door.angle().read()).fmul_m(ONE_HUNDREDTH_AT_872338.get());
        door.ang_vel().write(v.fsub(d).to_f32());
    } else {
        let f = if flags & 0x20 != 0 {
            ZERO_POINT_97_AT_872318.get()
        } else {
            ZERO_POINT_97.get()
        };
        door.ang_vel().write(x(f).fmul_m(door.ang_vel().read()).to_f32());
    }

    let lim = if chassis {
        ONE_FIFTIETH_AT_872330.get()
    } else if flags & 0x100 != 0 {
        ONE_TWENTIETH_AT_872334.get()
    } else {
        k(0x8D3950)
    };
    let lim = x(lim);
    if !jp5(lim, x(door.ang_vel().read())) {
        door.ang_vel().write(lim.to_f32());
    } else if !jne_mask(lim.fchs(), x(door.ang_vel().read()), 0x41) {
        door.ang_vel().write(lim.fchs().to_f32());
    }

    let fixed = flags & 0x80 != 0;
    let na = x(door.ang_vel().read()).fadd_m(door.angle().read());
    door.angle().write(na.to_f32());
    if !fixed {
        door.door_state().write(0);
    }
    let open = door.open_angle().read();
    let closed = door.closed_angle().read();
    let open_lt_closed = !jp5(x(open), x(closed));
    let (at_open, at_closed) = if !open_lt_closed {
        let o = !na.fcom(x(open)).test_any(0x41);
        (o, !o && !jp5(na, x(closed)))
    } else {
        let o = !jp5(na, x(open));
        (o, !o && !jne_mask(na, x(closed), 0x41))
    };
    let mut ret = 0u8;
    if at_open {
        let v = x(door.ang_vel().read()).fmul_m(MINUS_FOUR_FIFTHS.get());
        door.angle().write(f32::from_bits(door.open_angle().read().to_bits()));
        door.ang_vel().write(v.to_f32());
        if !fixed {
            door.door_state().write(1);
        }
    } else if at_closed {
        door.angle().write(f32::from_bits(door.closed_angle().read().to_bits()));
        if flags & 0x10 != 0 && !fixed && !jne_mask(fabs(x(door.ang_vel().read())), x(ONE_TENTH_AT_87233C.get()), 0x41) {
            door.ang_vel().write(0.0);
            door.door_state().write(4);
            ret = 1;
        } else {
            let f = if flags & 0x20 != 0 {
                MINUS_NINE_TENTHS.get()
            } else {
                MINUS_TWO_FIFTHS.get()
            };
            door.ang_vel().write(x(door.ang_vel().read()).fmul_m(f).to_f32());
            if !fixed {
                door.door_state().write(2);
            }
        }
    }
    matrix_dtor(mp);
    ret
}

/// Clamp as ProcessPanel inlines it: `m = (-L > v) ? -L : v`; `L < m` -> L, else `(-L > v) ? -L :
/// v` (a NaN v stays).
fn bounce_clamp(v: f32) -> X87 {
    let l = x(BOUNCE_VEL_CHANGE_LIMIT.get());
    let nl = l.fchs();
    let m = if jne_mask(nl, x(v), 0x41) { x(v) } else { nl };
    if !jp5(l, m) {
        l
    } else if !jne_mask(nl, x(v), 0x41) {
        nl
    } else {
        x(v)
    }
}

/// `cp = Multiply3x3(vehicle matrix, frame position)` (the frame matrix wrapped in a CMatrix); `d =
/// GetSpeed(cp) - (move + turn x cp)` (operand order of the bytes; gta-reversed adds `cp x turn`),
/// the sum's x/y stored as f32; `av = Multiply3x3(d, vehicle matrix)` (inverse rotation). Return:
/// `pos -= mult * rot * timeStep` (mult = returnMult when both multipliers are `> -1.0`, else 0.02
/// / 0.1 for axis 2 / others; the x product is stored as f32 before the time step multiply, the z
/// one after); `pos *= pow(damp, timeStep)` (damp = dampMult, or 0.98 / 0.95); `rot += timeStep *
/// pos`. The frame matrix gets the rotation (axis 0: right.y = rot.z, right.z = rot.y; 1: fwd.x =
/// rot.z, fwd.z = rot.x; 2: up.y = rot.x, up.x = rot.y), `UpdateRW`, destroyed.
#[hook(addr = 0x6F49A0, conv = thiscall, name = "CBouncingPanel::ProcessPanel", expect = "6A FF 68 68 8A 84 00", this = "CBouncingPanel")]
#[allow(clippy::too_many_arguments)]
pub fn process_panel(
    pn: BouncingPanel, veh: Vehicle,
    frame: GPtr<u8>,
    mx: f32,
    my: f32,
    mz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    ret_mult: f32,
    damp_mult: f32) {
    let mut fm = [0u32; 0x12];
    let fmp = GPtr::from_raw(&raw mut fm).cast::<u8>();
    matrix_ctor_rw(fmp, frame.byte_add(0x10), 0);
    let mut cp = [0f32; 3];
    multiply3x3_mv(vec_ptr(&mut cp), veh.matrix().get().ptr(), fmp.byte_add(0x30));
    let mut vel = [0f32; 3];
    physical_get_speed(veh.into(), GPtr::<u8>::cast::<sa_math::vector::CVector>(vec_ptr(&mut vel)), sa_math::vector::CVector::new(f32::from_bits(cp[0].to_bits()), f32::from_bits(cp[1].to_bits()), f32::from_bits(cp[2].to_bits())));
    let mut turn = [tx, ty, tz];
    let mut xo = [0f32; 3];
    let xr = cross_product(vec_ptr(&mut xo), vec_ptr(&mut turn), vec_ptr(&mut cp));
    let sz = x(mz).fadd_m(rd::<f32>(xr, 8));
    let sy = x(my).fadd_m(rd::<f32>(xr, 4)).to_f32();
    let sx = x(mx).fadd_m(rd::<f32>(xr, 0)).to_f32();
    let mut d = [
        x(vel[0]).fsub_m(sx).to_f32(),
        x(vel[1]).fsub_m(sy).to_f32(),
        sz.fsubr_m(vel[2]).to_f32(),
    ];
    let mut avo = [0f32; 3];
    let r = multiply3x3_vm(vec_ptr(&mut avo), vec_ptr(&mut d), veh.matrix().get().ptr());
    let av = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];

    let axis = pn.axis().read();
    let lim = |pn: BouncingPanel, off: isize, v: f32| {
        let n = bounce_clamp(v)
            .fmul_m(pn.angle_limit().read())
            .fadd_m(rd::<f32>(pn.into(), off));
        wr::<f32>(pn.into(), off, n.to_f32());
    };
    match axis {
        0 => {
            lim(pn, 0x18, av[2]);
            lim(pn, 0x1C, av[1]);
        }
        1 => {
            lim(pn, 0x14, av[2]);
            lim(pn, 0x1C, av[1]);
        }
        2 => {
            lim(pn, 0x14, av[1]);
            lim(pn, 0x18, av[0]);
        }
        _ => {}
    }

    let ts = time_step();
    let neg1 = x(MINUS_ONE.get());
    let (rm, dm) = if !jne_mask(x(ret_mult), neg1, 0x41) && !jne_mask(x(damp_mult), neg1, 0x41) {
        (ret_mult, damp_mult)
    } else if axis == 2 {
        (BOUNCE_HANGING_RETURN_MULT.get(), BOUNCE_HANGING_DAMP_MULT.get())
    } else {
        (BOUNCE_SPRING_RETURN_MULT.get(), BOUNCE_SPRING_DAMP_MULT.get())
    };
    let pz = x(rm).fmul_m(pn.rotation().z().read());
    let py = x(rm).fmul_m(pn.rotation().y().read());
    let px = x(rm).fmul_m(pn.rotation().x().read()).to_f32();
    let az = pz.fmul_m(ts).to_f32();
    let ay = py.fmul_m(ts);
    let ax = x(px).fmul_m(ts);
    pn.pos().x().write(x(pn.pos().x().read()).fsub(ax).to_f32());
    pn.pos().y().write(x(pn.pos().y().read()).fsub(ay).to_f32());
    pn.pos().z().write(x(pn.pos().z().read()).fsub_m(az).to_f32());
    let p = X87::from_f64_exact(sa_core::orig::x87_binary(
        0x822130,
        x(dm).to_f64(),
        x(ts).to_f64(),
    ));
    for off in [0x14, 0x18, 0x1C] {
        wr::<f32>(pn.into(), off, p.fmul_m(rd::<f32>(pn.into(), off)).to_f32());
    }
    let ts = time_step();
    let cz = x(ts).fmul_m(pn.pos().z().read());
    let cy = x(ts).fmul_m(pn.pos().y().read());
    let cx = x(ts).fmul_m(pn.pos().x().read());
    pn.rotation().x().write(cx.fadd_m(pn.rotation().x().read()).to_f32());
    pn.rotation().y().write(cy.fadd_m(pn.rotation().y().read()).to_f32());
    pn.rotation().z().write(cz.fadd_m(pn.rotation().z().read()).to_f32());

    match pn.axis().read() {
        0 => {
            wr::<u32>(fmp, 4, pn.rotation().z().read().to_bits());
            wr::<u32>(fmp, 8, pn.rotation().y().read().to_bits());
        }
        1 => {
            wr::<u32>(fmp, 0x10, pn.rotation().z().read().to_bits());
            wr::<u32>(fmp, 0x18, pn.rotation().x().read().to_bits());
        }
        2 => {
            wr::<u32>(fmp, 0x24, pn.rotation().x().read().to_bits());
            wr::<u32>(fmp, 0x20, pn.rotation().y().read().to_bits());
        }
        _ => {}
    }
    matrix_update_rw(fmp);
    matrix_dtor(fmp);
}

pub const HOOKS: &[HookReg] = &[HOOK_PROCESS_IMPACT, HOOK_PROCESS, HOOK_PROCESS_PANEL];

sa_core::globals! {
    list GLOBALS;
    /// `BOUNCE_SPRING_DAMP_MULT`
    pub(crate) static BOUNCE_SPRING_DAMP_MULT @ 0x8D3954: f32 = 0.95;
    /// `BOUNCE_SPRING_RETURN_MULT`
    pub(crate) static BOUNCE_SPRING_RETURN_MULT @ 0x8D3958: f32 = 0.1;
    /// `BOUNCE_VEL_CHANGE_LIMIT`
    pub(crate) static BOUNCE_VEL_CHANGE_LIMIT @ 0x8D395C: f32 = 0.1;
    /// `BOUNCE_HANGING_DAMP_MULT`
    pub(crate) static BOUNCE_HANGING_DAMP_MULT @ 0x8D3960: f32 = 0.98;
    /// `BOUNCE_HANGING_RETURN_MULT`
    pub(crate) static BOUNCE_HANGING_RETURN_MULT @ 0x8D3964: f32 = 0.02;
}
