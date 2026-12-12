//! Key-frame callbacks of the RpHAnim and RpUVAnim interpolation schemes (interpolate, blend, add, mul-recip,
//! stream read / write / size), the RpHAnim frame and RpUVAnim material stream-write callbacks and the
//! `RtAnimAnimation` stream writer. Ported from the 1.0 US bytes (RenderWare is not reversed in gta-reversed).
//!
//! RpHAnim key frame (0x24): +0 previous frame, +4 time, +8 quaternion (x, y, z, w), +0x18 translation.
//! RpUVAnim key frame (0x20): +0 previous frame, +4 time, +8 six UV parameters.

use sa_core::abi::HookReg;
use sa_core::field::gf;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::anim::{hanim_ext, uv_ext};
use crate::bindings::{read_int32, read_real, rw_stream_write_int32, stream_write_chunk_header};
use sa_core::bindings::rw_stream_write;
use crate::common::{p8, rd, wr, x};
use crate::rt_quat::{acos_inline_wide, sin_inline};
use crate::stream::rw_stream_write_real;

orig! {
    /// An interpolator info's `(animation) -> size` / `(animation, stream)` callbacks (+0x28, +0x24)
    fn call_anim_size_cb(f: u32, anim: GPtr<u8>) -> u32 = cdecl dyn => unported;
    fn call_anim_write_cb(f: u32, anim: GPtr<u8>, stream: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
}

const ZERO: usize = 0x858B50;
const ONE: usize = 0x858624;
/// The dot product below which the key frames are slerped rather than lerped.
const SLERP_LIMIT: usize = 0x863E2C;
const PI: usize = 0x858CB8;
const MINUS_PI: usize = 0x858CC0;
const TWO_PI: usize = 0x858CBC;
const RW_VERSION: u32 = 0x36003;
const RW_BUILD: u32 = 0xFFFF;

fn f(p: GPtr<u8>, o: isize) -> f32 {
    rd::<f32>(p, o)
}

/// The quaternion and translation of `out` between `k1` and `k2` at `t` (`f32` scratch, as stored), `dot` the
/// full-width quaternion dot: translation `(k2 - k1) t + k1`; a negative dot negates `k2`'s quaternion in place;
/// below the slerp limit the weights are `sin((1 - t) w) / sin w` and `sin(t w) / sin w` with `w = acos(dot)`, else
/// `1 - t` and `t`.
fn slerp_key_frames(out: GPtr<u8>, k1: GPtr<u8>, k2: GPtr<u8>, mut dot: X87, t: f32) {
    for o in [0x18, 0x1C, 0x20] {
        wr::<f32>(out, o, x(f(k2, o)).fsub_m(f(k1, o)).fmul_m(t).fadd_m(f(k1, o)).to_f32());
    }
    if !dot.fcom(x(gf(ZERO))).test_parity(5) {
        dot = dot.fchs();
        for o in [8, 0xC, 0x10, 0x14] {
            wr::<f32>(k2, o, x(f(k2, o)).fchs().to_f32());
        }
    }
    let mut s = x(gf(ONE)).fsub_m(t).to_f32();
    let mut u = t;
    if dot.fcom(x(gf(SLERP_LIMIT))).c0() {
        let omega = acos_inline_wide(dot);
        let inv = sin_inline(omega).fdivr_m(gf(ONE));
        s = sin_inline(omega.fmul_m(s)).fmul(inv).to_f32();
        u = sin_inline(omega.fmul_m(u)).fmul(inv).to_f32();
    }
    for o in [8, 0xC, 0x10, 0x14] {
        wr::<f32>(out, o, x(u).fmul_m(f(k2, o)).fadd(x(s).fmul_m(f(k1, o))).to_f32());
    }
}

/// `RpHAnimKeyFrameInterpolate(out, k1, k2, time)` (0x7C5CA0): `t = (time - k1.time) / (k2.time - k1.time)`.
#[hook(addr = 0x7C5CA0, conv = cdecl, name = "RpHAnimKeyFrameInterpolate", expect = "53 56 8B 74 24 10 57 8B 7C 24 18 8B 5C 24 10 D9 47 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes",
       note = "negates k2's quaternion in place; keeps t / 1 - t in its own argument slots")]
pub fn hanim_key_frame_interpolate(out: GPtr<u8>, k1: GPtr<u8>, k2: GPtr<u8>, time: f32) {
    let dot = x(f(k2, 8)).fmul_m(f(k1, 8)).fadd(x(f(k1, 0xC)).fmul_m(f(k2, 0xC))).fadd(x(f(k2, 0x10)).fmul_m(f(k1, 0x10))).fadd(x(f(k1, 0x14)).fmul_m(f(k2, 0x14)));
    let t = x(time).fsub_m(f(k1, 4)).fdiv(x(f(k2, 4)).fsub_m(f(k1, 4))).to_f32();
    slerp_key_frames(out, k1, k2, dot, t);
}

/// `RpHAnimKeyFrameBlend(out, k1, k2, alpha)` (0x7C60C0).
#[hook(addr = 0x7C60C0, conv = cdecl, name = "RpHAnimKeyFrameBlend", expect = "53 56 8B 74 24 10 57 8B 7C 24 18 8B 5C 24 10 D9 47 0C",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes",
       note = "negates k2's quaternion in place; keeps the weights in its own argument slots")]
pub fn hanim_key_frame_blend(out: GPtr<u8>, k1: GPtr<u8>, k2: GPtr<u8>, alpha: f32) {
    let dot = x(f(k2, 0xC)).fmul_m(f(k1, 0xC)).fadd(x(f(k2, 8)).fmul_m(f(k1, 8))).fadd(x(f(k2, 0x10)).fmul_m(f(k1, 0x10))).fadd(x(f(k2, 0x14)).fmul_m(f(k1, 0x14)));
    slerp_key_frames(out, k1, k2, dot, alpha);
}

/// `RpHAnimKeyFrameStreamRead(stream, animation)` (0x7C64C0): per key frame its 8 reals and the byte offset of
/// its previous frame; the animation, or null on a failed read.
#[hook(addr = 0x7C64C0, conv = cdecl, name = "RpHAnimKeyFrameStreamRead", expect = "53 8B 5C 24 0C 55 56 8B 43 04",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "reads a stream")]
pub fn hanim_key_frame_stream_read(stream: GPtr<u8>, anim: GPtr<u8>) -> GPtr<u8> {
    let base = p8(rd::<u32>(anim, 0x10));
    let mut kf = base;
    let mut i = 0;
    while i < rd::<i32>(anim, 4) {
        if read_real(stream, kf.byte_add(4), 0x20).is_null() {
            return GPtr::NULL;
        }
        let mut prev = 0u32;
        if read_int32(stream, GPtr::from_raw(&mut prev as *mut u32).cast(), 4).is_null() {
            return GPtr::NULL;
        }
        wr::<u32>(kf, 0, base.addr() as u32 + prev / 0x24 * 0x24);
        kf = kf.byte_add(0x24);
        i += 1;
    }
    anim
}

/// `RpHAnimKeyFrameStreamWrite(animation, stream)` (0x7C6540): per key frame its 8 reals and the byte offset of
/// its previous frame; 1, or 0 on a failed write.
#[hook(addr = 0x7C6540, conv = cdecl, name = "RpHAnimKeyFrameStreamWrite", expect = "53 55 8B 6C 24 0C 56 57 33 FF",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn hanim_key_frame_stream_write(anim: GPtr<u8>, stream: GPtr<u8>) -> u32 {
    let base = rd::<u32>(anim, 0x10);
    let mut kf = p8(base);
    let mut i = 0;
    while i < rd::<i32>(anim, 4) {
        if rw_stream_write_real(stream, kf.byte_add(4), 0x20).is_null() {
            return 0;
        }
        let mut prev = rd::<u32>(kf, 0).wrapping_sub(base);
        if rw_stream_write_int32(stream, GPtr::from_raw(&mut prev as *mut u32).cast(), 4).is_null() {
            return 0;
        }
        kf = kf.byte_add(0x24);
        i += 1;
    }
    1
}

/// `RpHAnimKeyFrameMulRecip(frame, start)` (0x7C65C0): `frame.q = frame.q * conj(start.q) / |start.q|^2`,
/// `frame.t -= start.t`. A start quaternion of norm <= 0 leaves the original's uninitialised stack locals as
/// the inverse; the port uses zeros there.
#[hook(addr = 0x7C65C0, conv = cdecl, name = "RpHAnimKeyFrameMulRecip", expect = "8B 4C 24 08 83 EC 20 D9 41 0C",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes",
       note = "a zero start quaternion reads uninitialised stack in the original")]
pub fn hanim_key_frame_mul_recip(frame: GPtr<u8>, start: GPtr<u8>) {
    let (sx, sy, sz, sw) = (f(start, 8), f(start, 0xC), f(start, 0x10), f(start, 0x14));
    let n = x(sx).fmul_m(sx).fadd(x(sy).fmul_m(sy)).fadd(x(sz).fmul_m(sz)).fadd(x(sw).fmul_m(sw));
    let (mut ix, mut iy, mut iw, mut iz) = (0.0f32, 0.0f32, 0.0f32, x(0.0));
    if !n.fcom(x(gf(ZERO))).test_any(0x41) {
        let k = n.fdivr_m(gf(ONE));
        iw = k.fmul_m(sw).to_f32();
        let nk = k.fchs();
        ix = x(sx).fmul(nk).to_f32();
        iy = x(sy).fmul(nk).to_f32();
        iz = nk.fmul_m(sz);
    }
    let (ax, ay, az, aw) = (f(frame, 8), f(frame, 0xC), f(frame, 0x10), f(frame, 0x14));
    let w = x(aw).fmul_m(iw).fsub(x(ay).fmul_m(iy).fadd(x(ax).fmul_m(ix)).fadd(x(az).fmul(iz)));
    wr::<f32>(frame, 0x14, w.to_f32());
    let qx = x(az).fmul_m(iy).fsub(x(ay).fmul(iz)).fadd(x(aw).fmul_m(ix)).fadd(x(ax).fmul_m(iw));
    wr::<f32>(frame, 8, qx.to_f32());
    let qy = x(ax).fmul(iz).fsub(x(az).fmul_m(ix)).fadd(x(aw).fmul_m(iy)).fadd(x(ay).fmul_m(iw));
    wr::<f32>(frame, 0xC, qy.to_f32());
    let qz = x(ay).fmul_m(ix).fsub(x(ax).fmul_m(iy)).fadd(x(aw).fmul(iz)).fadd(x(az).fmul_m(iw));
    wr::<f32>(frame, 0x10, qz.to_f32());
    for o in [0x18, 0x1C, 0x20] {
        wr::<f32>(frame, o, x(f(frame, o)).fsub_m(f(start, o)).to_f32());
    }
}

/// `RpHAnimKeyFrameAdd(out, a, b)` (0x7C6720): `out.q = b.q * a.q`, `out.t = a.t + b.t`, reading and writing in
/// the original's order (`out` may be `a` or `b`).
#[hook(addr = 0x7C6720, conv = cdecl, name = "RpHAnimKeyFrameAdd", expect = "8B 44 24 0C 8B 4C 24 08 8B 54 24 04",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn hanim_key_frame_add(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) {
    let w = x(f(b, 0x14)).fmul_m(f(a, 0x14)).fsub(x(f(b, 0xC)).fmul_m(f(a, 0xC)).fadd(x(f(b, 8)).fmul_m(f(a, 8))).fadd(x(f(b, 0x10)).fmul_m(f(a, 0x10))));
    wr::<f32>(out, 0x14, w.to_f32());
    wr::<f32>(out, 8, x(f(a, 0xC)).fmul_m(f(b, 0x10)).fsub(x(f(b, 0xC)).fmul_m(f(a, 0x10))).to_f32());
    wr::<f32>(out, 0xC, x(f(b, 8)).fmul_m(f(a, 0x10)).fsub(x(f(a, 8)).fmul_m(f(b, 0x10))).to_f32());
    wr::<f32>(out, 0x10, x(f(b, 0xC)).fmul_m(f(a, 8)).fsub(x(f(b, 8)).fmul_m(f(a, 0xC))).to_f32());
    for o in [8, 0xC, 0x10] {
        wr::<f32>(out, o, x(f(a, 0x14)).fmul_m(f(b, o)).fadd_m(f(out, o)).to_f32());
    }
    for o in [8, 0xC, 0x10] {
        wr::<f32>(out, o, x(f(b, 0x14)).fmul_m(f(a, o)).fadd_m(f(out, o)).to_f32());
    }
    for o in [0x18, 0x1C, 0x20] {
        wr::<f32>(out, o, x(f(a, o)).fadd_m(f(b, o)).to_f32());
    }
}

/// `cb_HANIMPLUGIN_RwFrame_StreamWrite(stream, len, frame, offset, size)` (0x7C48D0): version 0x100, the node id,
/// then for an owned hierarchy (flags bit 0 clear) its node count, flags, key-frame size and per node its id,
/// index and flags; else a 0 node count. The stream, or null on a failed write.
#[hook(addr = 0x7C48D0, conv = cdecl, name = "cb_HANIMPLUGIN_RwFrame_StreamWrite", expect = "51 53 55 56 57 8B 7C 24 18",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn hanim_frame_stream_write(stream: GPtr<u8>, _len: i32, frame: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let mut word = 0x100u32;
    let w = |p: GPtr<u8>| !rw_stream_write_int32(stream, p, 4).is_null();
    if !w(GPtr::from_raw(&mut word as *mut u32).cast()) {
        return GPtr::NULL;
    }
    let e = hanim_ext(frame);
    if !w(e) {
        return GPtr::NULL;
    }
    let h = p8(rd::<u32>(e, 4));
    if h.is_null() || rd::<u8>(h, 0) & 1 != 0 {
        word = 0;
        return if w(GPtr::from_raw(&mut word as *mut u32).cast()) { stream } else { GPtr::NULL };
    }
    if !w(h.byte_add(4)) || !w(h) || !w(p8(rd::<u32>(h, 0x20)).byte_add(0x20)) {
        return GPtr::NULL;
    }
    let mut node = p8(rd::<u32>(h, 0x10));
    let mut i = 0;
    while i < rd::<i32>(h, 4) {
        if !w(node) || !w(node.byte_add(4)) || !w(node.byte_add(8)) {
            return GPtr::NULL;
        }
        node = node.byte_add(0x10);
        i += 1;
    }
    stream
}

/// The material's eight UV-animation slots.
fn uv_slots(material: GPtr<u8>) -> GPtr<u8> {
    uv_ext(material).byte_add(8)
}

/// `cb_UVANIMPLUGIN_RpMaterial_StreamWrite(stream, len, material, offset, size)` (0x7CBB70): a chunk (type 1)
/// with the mask of used slots and the 0x20-byte name of each slot's animation; the stream, or null when the
/// header or mask write failed.
#[hook(addr = 0x7CBB70, conv = cdecl, name = "cb_UVANIMPLUGIN_RpMaterial_StreamWrite", expect = "51 8B 44 24 10 53 56",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn uvanim_material_stream_write(stream: GPtr<u8>, _len: i32, material: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let slots = uv_slots(material);
    let (mut mask, mut size) = (0u32, 4u32);
    for i in 0..8 {
        if rd::<u32>(slots, i * 4) != 0 {
            mask |= 1 << i;
            size += 0x20;
        }
    }
    if stream_write_chunk_header(stream, 1, size, RW_VERSION, RW_BUILD).is_null() {
        return GPtr::NULL;
    }
    if rw_stream_write_int32(stream, GPtr::from_raw(&mut mask as *mut u32).cast(), 4).is_null() {
        return GPtr::NULL;
    }
    for i in 0..8 {
        let interp = p8(rd::<u32>(slots, i * 4));
        if !interp.is_null() {
            rw_stream_write(stream, p8(rd::<u32>(p8(rd::<u32>(interp, 0)), 0x14)), 0x20);
        }
    }
    stream
}

/// `cb_UVANIMPLUGIN_RpMaterial_StreamGetSize(material, offset, size)` (0x7CBF20): 0 without animations, else the
/// chunk header and mask (0x10) and 0x20 per used slot.
#[hook(addr = 0x7CBF20, conv = cdecl, name = "cb_UVANIMPLUGIN_RpMaterial_StreamGetSize", expect = "8B 15 D0 B8 C9 00 56",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn uvanim_material_stream_get_size(material: GPtr<u8>, _offset: i32, _size: i32) -> u32 {
    let slots = uv_slots(material);
    let used = (0..8).filter(|&i| rd::<u32>(slots, i * 4) != 0).count() as u32;
    if used == 0 { 0 } else { 0x10 + 0x20 * used }
}

/// `RpUVAnimParamKeyFrameBlend(out, a, b, alpha)` (0x7CC6A0): component-wise lerp, the angle (+8) along the
/// shorter way (its difference wrapped into [-pi, pi] by 2 pi).
#[hook(addr = 0x7CC6A0, conv = cdecl, name = "RpUVAnimParamKeyFrameBlend", expect = "8B 4C 24 08 56 8B 74 24 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn uvanim_param_key_frame_blend(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, alpha: f32) {
    let mut d = x(f(b, 8)).fsub_m(f(a, 8));
    if !d.fcom(x(gf(MINUS_PI))).test_parity(5) {
        d = d.fadd_m(gf(TWO_PI));
    } else if !d.fcom(x(gf(PI))).test_any(0x41) {
        d = d.fsub_m(gf(TWO_PI));
    }
    wr::<f32>(out, 8, d.fmul_m(alpha).fadd_m(f(a, 8)).to_f32());
    for o in [0xC, 0x10, 0x14, 0x18, 0x1C] {
        wr::<f32>(out, o, x(f(b, o)).fsub_m(f(a, o)).fmul_m(alpha).fadd_m(f(a, o)).to_f32());
    }
}

/// `_rpUVAnimCustomDataStreamWrite(custom, stream)` (0x7CBFD0): the 0x20-byte name, then 8 node ids; the
/// custom data, or null on a failed write.
#[hook(addr = 0x7CBFD0, conv = cdecl, name = "_rpUVAnimCustomDataStreamWrite", expect = "56 8B 74 24 08 57 8B 7C 24 10 6A 20",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn uvanim_custom_data_stream_write(custom: GPtr<u8>, stream: GPtr<u8>) -> GPtr<u8> {
    if rw_stream_write(stream, custom, 0x20).is_null() {
        return GPtr::NULL;
    }
    if rw_stream_write_int32(stream, custom.byte_add(0x20), 0x20).is_null() { GPtr::NULL } else { custom }
}

/// `RpUVAnimKeyFrameStreamWrite(animation, stream)` (0x7CC920): a 0 word, the custom data, then per key frame
/// its 7 reals and the index of its previous frame; 1, or 0 on a failed write.
#[hook(addr = 0x7CC920, conv = cdecl, name = "RpUVAnimKeyFrameStreamWrite", expect = "83 EC 08 53 8B 5C 24 14",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn uvanim_key_frame_stream_write(anim: GPtr<u8>, stream: GPtr<u8>) -> u32 {
    let mut word = 0u32;
    if rw_stream_write_int32(stream, GPtr::from_raw(&mut word as *mut u32).cast(), 4).is_null() {
        return 0;
    }
    if uvanim_custom_data_stream_write(p8(rd::<u32>(anim, 0x14)), stream).is_null() {
        return 0;
    }
    let base = rd::<u32>(anim, 0x10);
    let mut kf = p8(base);
    let mut i = 0;
    while i < rd::<i32>(anim, 4) {
        if rw_stream_write_real(stream, kf.byte_add(4), 0x1C).is_null() {
            return 0;
        }
        word = ((rd::<u32>(kf, 0).wrapping_sub(base) as i32) >> 5) as u32;
        if rw_stream_write_int32(stream, GPtr::from_raw(&mut word as *mut u32).cast(), 4).is_null() {
            return 0;
        }
        kf = kf.byte_add(0x20);
        i += 1;
    }
    1
}

/// `RpUVAnimKeyFrameStreamGetSize(animation)` (0x7CC9D0): the custom data, a word and 0x20 per key frame.
#[hook(addr = 0x7CC9D0, conv = cdecl, name = "RpUVAnimKeyFrameStreamGetSize", expect = "56 8B 74 24 08 8B 46 14 50",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn uvanim_key_frame_stream_get_size(anim: GPtr<u8>) -> u32 {
    let custom = crate::generated::generated_leaves::g_rp_uvanim_custom_data_stream_get_size_7cc010();
    (rd::<u32>(anim, 4) << 5).wrapping_add(custom + 4)
}

/// `RpUVAnimLinearKeyFrameMulRecip(frame, start)` (0x7CCB30): with `k = 1 / det(start)` (skipped for a zero
/// determinant) the 2x2 part becomes the original's mix of `-k start` terms, then `frame.t -= start.t`.
#[hook(addr = 0x7CCB30, conv = cdecl, name = "RpUVAnimLinearKeyFrameMulRecip", expect = "8B 54 24 08 8B 4C 24 04 83 EC 20",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn uvanim_linear_key_frame_mul_recip(frame: GPtr<u8>, start: GPtr<u8>) {
    let det = x(f(start, 8)).fmul_m(f(start, 0x14)).fsub(x(f(start, 0xC)).fmul_m(f(start, 0x10)));
    let c = det.fcom(x(gf(ZERO)));
    if !(c.test_any(0x40) && !c.test_any(0x04)) {
        let k = det.fdivr_m(gf(ONE));
        let (m0, m1, m2, m3) = (f(frame, 8), f(frame, 0xC), f(frame, 0x10), f(frame, 0x14));
        let ks3 = k.fmul_m(f(start, 0x14));
        let nks1 = k.fmul_m(f(start, 0xC)).fchs();
        let l18 = k.fmul_m(f(start, 0x10)).fchs().to_f32();
        wr::<f32>(frame, 8, nks1.fmul(x(m2)).fadd(ks3.fmul(x(m0))).to_f32());
        wr::<f32>(frame, 0xC, nks1.fmul_m(m3).fadd(ks3.fmul_m(m1)).to_f32());
        wr::<f32>(frame, 0x10, x(m2).fadd(x(m0)).fmul_m(l18).to_f32());
        wr::<f32>(frame, 0x14, x(m3).fadd_m(m1).fmul_m(l18).to_f32());
    }
    for o in [0x18, 0x1C] {
        wr::<f32>(frame, o, x(f(frame, o)).fsub_m(f(start, o)).to_f32());
    }
}

/// The interpolator info (`[animation]`) callback at `slot`.
fn info_cb(anim: GPtr<u8>, slot: isize) -> u32 {
    rd::<u32>(p8(rd::<u32>(anim, 0)), slot)
}

/// `RtAnimAnimationStreamWrite(animation, stream)` (0x7CD410): a chunk (0x1B, header result unchecked), version
/// 0x100, the scheme id, frame count, flags and duration, then the scheme's key frames; 1, or 0 on a failed write.
#[hook(addr = 0x7CD410, conv = cdecl, name = "RtAnimAnimationStreamWrite", expect = "51 56 8B 74 24 0C 57 56 8B 06",
       unverified = "frontier2-rw1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn rt_anim_animation_stream_write(anim: GPtr<u8>, stream: GPtr<u8>) -> u32 {
    let mut version = 0x100u32;
    let size = call_anim_size_cb(info_cb(anim, 0x28), anim).wrapping_add(0x14);
    stream_write_chunk_header(stream, 0x1B, size, RW_VERSION, RW_BUILD);
    let w = |p: GPtr<u8>| !rw_stream_write_int32(stream, p, 4).is_null();
    if !w(GPtr::from_raw(&mut version as *mut u32).cast()) || !w(p8(rd::<u32>(anim, 0))) || !w(anim.byte_add(4)) || !w(anim.byte_add(8)) {
        return 0;
    }
    if rw_stream_write_real(stream, anim.byte_add(0xC), 4).is_null() {
        return 0;
    }
    call_anim_write_cb(info_cb(anim, 0x24), anim, stream);
    1
}

/// `RtAnimAnimationStreamGetSize(animation)` (0x7CD4D0): the scheme's key-frame size plus 0x14.
#[hook(addr = 0x7CD4D0, conv = cdecl, name = "RtAnimAnimationStreamGetSize", expect = "8B 44 24 04 50 8B 08 FF 51 28",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn rt_anim_animation_stream_get_size(anim: GPtr<u8>) -> u32 {
    call_anim_size_cb(info_cb(anim, 0x28), anim).wrapping_add(0x14)
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_HANIM_KEY_FRAME_INTERPOLATE,
    HOOK_HANIM_KEY_FRAME_BLEND,
    HOOK_HANIM_KEY_FRAME_STREAM_READ,
    HOOK_HANIM_KEY_FRAME_STREAM_WRITE,
    HOOK_HANIM_KEY_FRAME_MUL_RECIP,
    HOOK_HANIM_KEY_FRAME_ADD,
    HOOK_HANIM_FRAME_STREAM_WRITE,
    HOOK_UVANIM_MATERIAL_STREAM_WRITE,
    HOOK_UVANIM_MATERIAL_STREAM_GET_SIZE,
    HOOK_UVANIM_PARAM_KEY_FRAME_BLEND,
    HOOK_UVANIM_CUSTOM_DATA_STREAM_WRITE,
    HOOK_UVANIM_KEY_FRAME_STREAM_WRITE,
    HOOK_UVANIM_KEY_FRAME_STREAM_GET_SIZE,
    HOOK_UVANIM_LINEAR_KEY_FRAME_MUL_RECIP,
    HOOK_RT_ANIM_ANIMATION_STREAM_WRITE,
    HOOK_RT_ANIM_ANIMATION_STREAM_GET_SIZE,
];
