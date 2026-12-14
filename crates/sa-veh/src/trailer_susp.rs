//! `CTrailer::SetupSuspensionLines` (0x6CF1A0), user-hit at the level crossing.
//! Ported from the 1.0 US bytes; gta-reversed differs twice, the bytes are followed: the wheel-base average is
//! `|y0 + y1| * 0.5` (not `(|y0| + |y1|) * 0.5`), and all four wheel positions get the support height.

use sa_core::abi::HookReg;
use sa_core::bindings::{memory_malloc, rw_matrix_transform};
use sa_core::hook;
use sa_math::fpu::{fabs, gt, lt};
use sa_stream::bindings::get_wheel_posn;

use crate::bindings::automobile_setup_suspension_lines;
use crate::common::*;
use crate::mvpd_v2::magnitude;
use sa_core::mem::GPtr;
use crate::views::Trailer;
use sa_core::views::RwFrame;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE;
use sa_core::rdata::FOUR;
use sa_core::rdata::MINUS_ONE;
use crate::globals::TRAILER_SUSPENSION_FORCE;

/// Otherwise the collision data gets six lines (allocated once, `CMemoryMgr::Malloc(0xC0, 0)`). The
/// box min z takes line 0's end when lower; the sphere radius the larger corner magnitude when
/// larger.
#[hook(addr = 0x6CF1A0, conv = thiscall, name = "CTrailer::SetupSuspensionLines", expect = "83 EC 5C 53 8B D9 0F BF",
       route = "L2", hazards = "heap-writes")]
#[allow(clippy::too_many_lines)]
pub fn trailer_setup_suspension_lines(this: GPtr<u8>) {
    let trailer = Trailer::from(this);
    let mi = g::<GPtr<u8>>(0xA9_B0C8 + 4 * trailer.model_index().read() as i16 as usize).read();
    let cm = entity_get_col_model(this);
    let cd = rd::<GPtr<u8>>(cm, 0x2C);
    if trailer.trailer_towed_ratio().bits().read() == 0xC47A_0000 {
        automobile_setup_suspension_lines(this);
        return;
    }
    if rd::<u32>(cd, 0x10) == 0 {
        wr::<u8>(cd, 6, 6);
        wr(cd, 0x10, memory_malloc(0xC0, 0));
    }
    let handling = || GPtr::<u8>::from(trailer.handling_data().read());
    let lines = || rd::<GPtr<u8>>(cd, 0x10);
    for i in 0..4isize {
        let mut w = [0f32; 3];
        get_wheel_posn(mi, i as i32, GPtr::from_raw(w.as_mut_ptr()).cast(), 0);
        wr(this, 0x838 + 4 * i, w[2]);
        w[2] = x(w[2]).fadd_m(rd::<f32>(handling(), 0xB8)).to_f32();
        let l = lines().byte_add(0x20 * i);
        wr(l, 0, w[0]);
        wr(l, 4, w[1]);
        wr(l, 8, w[2]);
        let h = handling();
        let d = x(rd::<f32>(h, 0xBC)).fsub_m(rd::<f32>(h, 0xB8)).fsub(x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()));
        w[2] = d.fadd_m(w[2]).to_f32();
        let l = lines().byte_add(0x20 * i);
        wr(l, 0x10, w[0]);
        wr(l, 0x14, w[1]);
        wr(l, 0x18, w[2]);
        let h = handling();
        wr(this, 0x878 + 4 * i, x(rd::<f32>(h, 0xB8)).fsub_m(rd::<f32>(h, 0xBC)).to_f32());
        let l = lines().byte_add(0x20 * i);
        wr(this, 0x888 + 4 * i, x(rd::<f32>(l, 8)).fsub_m(rd::<f32>(l, 0x18)).to_f32());
    }
    if lt(x(rd::<f32>(lines(), 0x18)), x(rd::<f32>(cm, 8))) {
        wr(cm, 8, rd::<u32>(lines(), 0x18));
    }
    let mut m = magnitude(cm);
    if !gt(m, magnitude(cm.byte_add(0xC))) {
        m = magnitude(cm.byte_add(0xC));
    }
    if gt(m, x(rd::<f32>(cm, 0x24))) {
        wr(cm, 0x24, m.to_f32());
    }
    let node = GPtr::<u8>::from(trailer.car_nodes().at(20).read());
    if !node.is_null() {
        let mut mat = [0u32; 16];
        for (k, v) in mat.iter_mut().enumerate() {
            *v = rd::<u32>(node, 0x10 + 4 * k as isize);
        }
        let mp: GPtr<u8> = GPtr::from_raw(mat.as_mut_ptr()).cast();
        let mut p = RwFrame::from(node).object().parent().read();
        while !p.is_null() {
            rw_matrix_transform(mp, p.byte_add(0x10), 2);
            p = rd::<GPtr<u8>>(p, 4);
            if p == node {
                break;
            }
        }
        wr(this, 0x9E8, mat[14]);
    }
    let (min_x, max_y, max_z, min_z) = (rd::<u32>(cm, 0), rd::<u32>(cm, 0x10), rd::<u32>(cm, 0x14), rd::<u32>(cm, 8));
    let put = |off: isize, v: [u32; 3]| {
        let l = lines().byte_add(off);
        wr(l, 0, v[0]);
        wr(l, 4, v[1]);
        wr(l, 8, v[2]);
    };
    put(0x80, [min_x, max_y, max_z]);
    put(0x90, [min_x, max_y, min_z]);
    let neg = x(f32::from_bits(min_x)).fmul_m(MINUS_ONE.get()).to_f32().to_bits();
    put(0xA0, [neg, max_y, rd::<u32>(cm, 0x14)]);
    put(0xB0, [neg, max_y, rd::<u32>(cm, 8)]);
    let l = lines();
    let a = fabs(x(rd::<f32>(l, 0x84)));
    let ratio = a.fdiv(fabs(x(rd::<f32>(l, 0x24)).fadd_m(rd::<f32>(l, 4))).fmul_m(HALF.get()).fadd(a));
    let c = x(rd::<f32>(handling(), 0xAC)).fmul_m(FOUR.get());
    let one = ONE.get();
    let h = ratio
        .fdiv(c)
        .fsubr_m(one)
        .fmul_m(trailer.suspension_spring_length().at(0).read())
        .fadd(x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()).fsub_m(rd::<f32>(l, 8)));
    wr(this, 0x898, h.to_f32());
    wr(this, 0x89C, h.to_f32());
    let s = x(rd::<f32>(l, 0x88));
    let f = x(TRAILER_SUSPENSION_FORCE.get());
    let q = x(one).fsub(ratio).fdiv(f.fadd(f)).fsubr_m(one);
    let end = s.fsub(s.fadd_m(trailer.front_height_above_road().read()).fdiv(q));
    wr(l, 0x98, end.to_f32());
    let l = lines();
    wr(l, 0xB8, rd::<u32>(l, 0x98));
    for i in 0..4isize {
        wr(this, 0x838 + 4 * i, x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()).fsub_m(trailer.front_height_above_road().read()).to_f32());
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TRAILER_SETUP_SUSPENSION_LINES];
