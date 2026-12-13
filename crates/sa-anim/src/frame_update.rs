//! STD-7: the frame update callbacks of `RpAnimBlendClumpUpdateAnimations` (batch `std7-anim-1`) and
//! `CQuaternion::Normalise`. Ported from the 1.0 US bytes with the original's x87 evaluation order (sums kept
//! in registers, f32 at every `fstp dword`); unverified (docs/verify/HOWTO.md).
//!
//! `AnimBlendFrameData` (0x18): +0 flags (bit 1 ignore orientation, bit 2 ignore translation, bit 3 has
//! velocity, bit 4 has z velocity), +4 bone position, +0x10 the key frame (`q` at +0, `t` at +0x10). The
//! update data: +0 "has partial" word, +4.. the null-terminated node pointer list (each pointer advanced by
//! one node, 0x18 bytes, per frame).
#![allow(clippy::unreadable_literal, clippy::needless_range_loop)]

use crate::views::AnimBlendNode;
use sa_core::view::View;
use crate::views::AnimBlendFrameDataFlags;
use crate::views::AnimBlendFrameData;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::*;
use crate::views::RpHAnimBlendInterpFrame;
use crate::views::AnimBlendSequenceFlags;
use crate::views::AnimBlendSequence;
use sa_core::rdata::ZERO;
use sa_core::rdata::TWO_AND_A_HALF;

/// `gpAnimBlendClump`
const ANIM_BLEND_CLUMP: usize = 0xB4EA0C;

use crate::bindings::node_get_current_translation;
use crate::bindings::node_get_current_translation_compressed;
use crate::bindings::node_get_end_translation;
use crate::bindings::node_get_end_translation_compressed;
use crate::bindings::node_update;
use crate::bindings::node_update_compressed;
use crate::bindings::quat_normalise;
orig! {
    /// `FrameUpdateCallBackSkinnedWithVelocityExtraction(c, fd)` (0x4D1680, `c` in EAX) and the 3D variant (0x4D1A50)
    fn skinned_with_velocity(c: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D1680 => frame_update_skinned_with_velocity;
    /// `FrameUpdateCallBackWithVelocityExtractionCompressedSkinned(c, fd)` (0x4D1DB0, `c` in EAX)
    fn compressed_with_velocity(c: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D1DB0 => frame_update_compressed_with_velocity;
    fn skinned_with_3d_velocity(c: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D1A50 => frame_update_skinned_with_3d_velocity;
}

fn zero() -> X87 {
    x(ZERO.get())
}

use sa_core::field::rdata_one as one;
/// `CQuaternion::Normalise()` (0x4D1610, thiscall): `s = ((x² + y²) + z²) + w²` (x87); `s == 0` → `w = 1`;
/// else each component `*= 1 / sqrt(s)` (the reciprocal kept in ST0).
#[hook(addr = 0x4D1610, conv = thiscall, name = "CQuaternion::Normalise", expect = "D9 41 0C D9 41 08 D9 41 04",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn quaternion_normalise(q: GPtr<u8>) {
    let c = |o: isize| x(rd::<f32>(q, o));
    let s = c(0).fmul(c(0)).fadd(c(4).fmul(c(4))).fadd(c(8).fmul(c(8))).fadd(c(0xC).fmul(c(0xC)));
    if !s.fcom(zero()).test_parity(0x44) {
        wr::<u32>(q, 0xC, 0x3F80_0000);
        return;
    }
    let inv = s.fsqrt().fdivr_m(one());
    for o in [0isize, 4, 8, 0xC] {
        wr::<f32>(q, o, inv.fmul_m(rd::<f32>(q, o)).to_f32());
    }
}

/// The velocity-extraction dispatch shared by the callbacks: frame flag bit 3 and the clump's ped position
/// (`gpAnimBlendClump` +0xC) set.
fn wants_velocity(fd: AnimBlendFrameData) -> bool {
    fd.flags().read().contains(AnimBlendFrameDataFlags::HAS_VELOCITY) && rd::<u32>(g::<GPtr<u8>>(ANIM_BLEND_CLUMP).read(), 0xC) != 0
}

/// `FrameUpdateCallBackSkinned(AnimBlendFrameData* fd, void* data)` (0x4D2B90, cdecl). With velocity
/// (`wants_velocity`): the 3D (flag bit 4) or planar velocity-extraction variant. Else: the partial blend sum
/// (when the update data's word is set: the blend amounts of the nodes with a sequence whose association has
/// the partial flag, +0x2E bit 4); each node with a sequence: `Update(t, q, f32(1 - partial))`, then, when its
/// sequence has a translation (+4 bit 1), `T += t` and `blendT += association blend`; `Q += q` or `Q -= q` by
/// the sign of the dot product `((w·W + z·Z) + y·Y) + x·X` (x87; NaN adds); each node pointer advances by one
/// node (the first entry is not null-checked). Unless flag bit 1: `Q` normalised into the key frame's `q`.
/// Unless flag bit 2: key frame `t = T·blendT + (1 - blendT)·bonePos` (the products stored as f32, the sum
/// with the x87 `1 - blendT`).
#[hook(addr = 0x4D2B90, conv = cdecl, name = "RpAnimBlend::FrameUpdateCallBackSkinned", expect = "83 EC 3C 55 8B 6C 24 44",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn frame_update_skinned(fd: AnimBlendFrameData, data: GPtr<u8>) {
    if wants_velocity(fd) {
        if fd.flags().read().contains(AnimBlendFrameDataFlags::HAS_Z_VELOCITY) {
            skinned_with_3d_velocity(data, fd.ptr());
        } else {
            skinned_with_velocity(data, fd.ptr());
        }
        return;
    }
    let kf = fd.key_frame().get().ptr();
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut blend_t = 0f32;
    let mut partial = 0f32;
    if rd::<u32>(data, 0) != 0 {
        let mut p = data.byte_add(4);
        let mut n = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        while !n.is_null() {
            if n.seq().is_some() {
                let a = n.blend_assoc().get();
                if (rd::<u8>(a.ptr(), 0x2E) >> 4) & 1 != 0 {
                    partial = x(a.blend_amount().read()).fadd_m(partial).to_f32();
                }
            }
            p = p.byte_add(4);
            n = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        }
    }
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        if node.seq().is_some() {
            let mut t = [0f32; 3];
            let mut q = [0f32; 4];
            let w = x(one()).fsub_m(partial).to_f32();
            node_update(node.ptr(), GPtr::from_raw(t.as_mut_ptr()).cast(), GPtr::from_raw(q.as_mut_ptr()).cast(), w);
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            let seq = node.seq().get();
            if seq.flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) {
                for i in 0..3 {
                    tsum[i] = x(t[i]).fadd_m(tsum[i]).to_f32();
                }
                blend_t = x(rd::<f32>(node.blend_assoc().get().ptr(), 0x18)).fadd_m(blend_t).to_f32();
            }
            let dot = x(q[3]).fmul_m(qsum[3]).fadd(x(q[2]).fmul_m(qsum[2])).fadd(x(q[1]).fmul_m(qsum[1])).fadd(x(q[0]).fmul_m(qsum[0]));
            if dot.fcom(zero()).test_parity(5) {
                for i in 0..4 {
                    qsum[i] = x(q[i]).fadd_m(qsum[i]).to_f32();
                }
            } else {
                for i in 0..4 {
                    qsum[i] = x(qsum[i]).fsub_m(q[i]).to_f32();
                }
            }
        }
        let node = rd::<GPtr<u8>>(p, 0);
        wr::<u32>(p, 0, node.addr() as u32 + 0x18);
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    let flags = fd.flags().read().bits();
    if flags & 2 == 0 {
        quat_normalise(GPtr::from_raw(qsum.as_mut_ptr()).cast());
        for (i, v) in qsum.iter().enumerate() {
            wr::<f32>(kf, i as isize * 4, *v);
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        apply_translation(fd, kf, tsum, blend_t);
    }
}

/// Key frame `t = T·b + (1 - b)·bonePos` as the callbacks store it.
fn apply_translation(fd: AnimBlendFrameData, kf: GPtr<u8>, tsum: [f32; 3], b: f32) {
    for i in 0..3 {
        wr::<f32>(kf, 0x10 + 4 * i as isize, x(tsum[i]).fmul_m(b).to_f32());
    }
    let k = x(one()).fsub_m(b);
    for i in 0..3isize {
        let o = 0x10 + 4 * i;
        wr::<f32>(kf, o, k.fmul_m(rd::<f32>(fd.ptr(), 4 + 4 * i)).fadd_m(rd::<f32>(kf, o)).to_f32());
    }
}

/// `FrameUpdateCallBackOffscreen(AnimBlendFrameData* fd, void* data)` (0x4D2E10, cdecl): only the
/// planar velocity extraction (`wants_velocity`), whatever flag bit 4 says.
#[hook(addr = 0x4D2E10, conv = cdecl, name = "FrameUpdateCallBackOffscreen", expect = "8B 44 24 04 F6 00 08",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn frame_update_offscreen(fd: AnimBlendFrameData, data: GPtr<u8>) {
    if wants_velocity(fd) {
        skinned_with_velocity(data, fd.ptr());
    }
}

/// Sums `+=` the way the callbacks store them: `f32(a + b)` with `a` loaded first.
pub fn add(a: f32, b: f32) -> f32 {
    x(a).fadd_m(b).to_f32()
}

/// The partial blend sum of the velocity variants: like [`frame_update_skinned`]'s, but associations with
/// flag 0x400 (+0x2E word bit 10) are left out.
fn partial_blend_no_add(data: GPtr<u8>) -> f32 {
    let mut partial = 0f32;
    if rd::<u32>(data, 0) != 0 {
        let mut p = data.byte_add(4);
        let mut n = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        loop {
            if n.seq().is_some() {
                let a = n.blend_assoc().get();
                let fl = a.flags().read().bits();
                if (fl as u8 >> 4) & 1 != 0 && (fl >> 10) & 1 == 0 {
                    partial = add(a.blend_amount().read(), partial);
                }
            }
            p = p.byte_add(4);
            n = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            if n.is_null() {
                break;
            }
        }
    }
    partial
}

/// `FrameUpdateCallBackSkinnedWithVelocityExtraction(c, fd)` (0x4D1680, `c` in EAX, `fd` on the stack, cdecl).
/// Partial sum without the 0x400 associations. Pass 1 (pointers not advanced): nodes with a sequence that has a
/// translation, whose association neither ignores the root translation (+0x2E bit 13) nor lacks velocity
/// extraction (bit 6): `GetCurrentTranslation(t, f32(1 - partial))`, `curr.y += t.y`, with bit 7 `curr.x +=
/// t.x`. Pass 2 (pointers advanced): `looped = Update(t, q, w)`; the quaternion sum as in the plain callback;
/// with a translation and no root-ignore: `T += t`; with velocity extraction: `delta.y += t.y` (bit 7: `delta.x
/// += t.x`), `anyLooped |= looped`, and when this node looped `GetEndTranslation(t, w)` into `loop`. Then unless
/// flag bit 1 the normalised quaternion; unless bit 2: the ped position (+0xC of `gpAnimBlendClump`) =
/// `delta - curr` (+ `loop` when any looped), key frame `t = (T.x - delta.x, T.y - delta.y, T.z)`, z adjusted
/// for z >= -0.8 (`+ bone.z`, or below -0.4 `+ (z·2.5 + 2)·bone.z`), then `x += bone.x`, `y += bone.y`.
#[hook(addr = 0x4D1680, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackSkinnedWithVelocityExtraction", expect = "83 EC 68 55 56 57 8B F8",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn frame_update_skinned_with_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    let kf = fd.key_frame().get().ptr();
    let partial = partial_blend_no_add(data);
    let mut curr = [0f32; 2];
    let mut delta = [0f32; 2];
    let mut lp = [0f32; 2];
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut any_looped = false;
    let mut t = [0f32; 3];
    let tp = GPtr::from_raw(t.as_mut_ptr()).cast::<u8>();
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        let seq = node.seq().get().ptr();
        if !seq.is_null() && AnimBlendSequence::from(seq).flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) {
            let a = node.blend_assoc().get();
            let fl = a.flags().read().bits();
            if (fl >> 13) & 1 == 0 && (fl as u8 >> 6) & 1 != 0 {
                node_get_current_translation(node.ptr(), tp, x(one()).fsub_m(partial).to_f32());
                curr[1] = add(curr[1], rd::<f32>(tp, 4));
                if rd::<u8>(rd::<GPtr<u8>>(rd::<GPtr<u8>>(p, 0), 0x14), 0x2E) >> 7 != 0 {
                    curr[0] = add(curr[0], rd::<f32>(tp, 0));
                }
            }
        }
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        if node.seq().is_some() {
            let w = x(one()).fsub_m(partial).to_f32();
            let mut q = [0f32; 4];
            let looped = node_update(node.ptr(), tp, GPtr::from_raw(q.as_mut_ptr()).cast(), w);
            let dot = x(q[3]).fmul_m(qsum[3]).fadd(x(q[2]).fmul_m(qsum[2])).fadd(x(q[1]).fmul_m(qsum[1])).fadd(x(q[0]).fmul_m(qsum[0]));
            if dot.fcom(zero()).test_parity(5) {
                for i in 0..4 {
                    qsum[i] = add(q[i], qsum[i]);
                }
            } else {
                for i in 0..4 {
                    qsum[i] = x(qsum[i]).fsub_m(q[i]).to_f32();
                }
            }
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            let seq = node.seq().get();
            let fl = rd::<u16>(node.blend_assoc().get().ptr(), 0x2E);
            if seq.flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) && (fl >> 13) & 1 == 0 {
                tsum[0] = add(tsum[0], rd::<f32>(tp, 0));
                tsum[1] = add(tsum[1], rd::<f32>(tp, 4));
                tsum[2] = add(rd::<f32>(tp, 8), tsum[2]);
                if (fl as u8 >> 6) & 1 != 0 {
                    delta[1] = add(delta[1], rd::<f32>(tp, 4));
                    if (fl as u8 >> 7) & 1 != 0 {
                        delta[0] = add(delta[0], rd::<f32>(tp, 0));
                    }
                    any_looped |= looped != 0;
                    if looped != 0 {
                        node_get_end_translation(node.ptr(), tp, w);
                        lp[1] = add(lp[1], rd::<f32>(tp, 4));
                        if rd::<u8>(rd::<GPtr<u8>>(rd::<GPtr<u8>>(p, 0), 0x14), 0x2E) >> 7 != 0 {
                            lp[0] = add(lp[0], rd::<f32>(tp, 0));
                        }
                    }
                }
            }
        }
        let node = rd::<GPtr<u8>>(p, 0);
        wr::<u32>(p, 0, node.addr() as u32 + 0x18);
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_ORIENTATION) {
        quat_normalise(GPtr::from_raw(qsum.as_mut_ptr()).cast());
        for (i, v) in qsum.iter().enumerate() {
            wr::<f32>(kf, i as isize * 4, *v);
        }
    }
    if fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        return;
    }
    let clump = g::<GPtr<u8>>(ANIM_BLEND_CLUMP).read();
    let ped = rd::<GPtr<u8>>(clump, 0xC);
    wr::<f32>(ped, 0, x(delta[0]).fsub_m(curr[0]).to_f32());
    let ped = rd::<GPtr<u8>>(clump, 0xC);
    wr::<f32>(ped, 4, x(delta[1]).fsub_m(curr[1]).to_f32());
    if any_looped {
        let ped = rd::<GPtr<u8>>(clump, 0xC);
        wr::<f32>(ped, 0, add(lp[0], rd::<f32>(ped, 0)));
        let ped = rd::<GPtr<u8>>(clump, 0xC);
        wr::<f32>(ped, 4, add(lp[1], rd::<f32>(ped, 4)));
    }
    RpHAnimBlendInterpFrame::from(kf).t().x().write(x(tsum[0]).fsub_m(delta[0]).to_f32());
    RpHAnimBlendInterpFrame::from(kf).t().y().write(x(tsum[1]).fsub_m(delta[1]).to_f32());
    RpHAnimBlendInterpFrame::from(kf).t().z().write(tsum[2]);
    let z = x(RpHAnimBlendInterpFrame::from(kf).t().z().read());
    if z.fcom(x(g::<f32>(0x858C9C).read())).test_parity(5) {
        let bz = fd.bone_pos().z().read();
        let v = if z.fcom(x(g::<f32>(0x858F0C).read())).test_parity(5) {
            x(bz)
        } else {
            z.fmul_m(TWO_AND_A_HALF.get()).fadd_m(g::<f32>(0x858CA0).read()).fmul_m(bz)
        };
        RpHAnimBlendInterpFrame::from(kf).t().z().write(v.fadd_m(RpHAnimBlendInterpFrame::from(kf).t().z().read()).to_f32());
    }
    RpHAnimBlendInterpFrame::from(kf).t().x().write(add(fd.bone_pos().x().read(), RpHAnimBlendInterpFrame::from(kf).t().x().read()));
    RpHAnimBlendInterpFrame::from(kf).t().y().write(add(fd.bone_pos().y().read(), RpHAnimBlendInterpFrame::from(kf).t().y().read()));
}

/// `FrameUpdateCallBackSkinnedWith3dVelocityExtraction(c, fd)` (0x4D1A50, `c` in EAX, `fd` on the stack, cdecl). The
/// partial sum as the planar variant (without the 0x400 associations). Pass 1 (pointers not advanced): nodes with a
/// sequence that has a translation and whose association has velocity extraction (+0x2E bit 6):
/// `GetCurrentTranslation(t, f32(1 - partial))`, `curr += t` (x, y, z). Pass 2 (pointers advanced): `looped =
/// Update(t, q, w)`; `Q += q` (no sign test, unlike the other callbacks); with a translation `T += t`, and with
/// velocity extraction `delta += t`, `anyLooped |= looped`, and when this node looped `GetEndTranslation(t, w)`
/// into `loop`. Unless flag bit 1 the normalised quaternion; unless bit 2: the ped position (+0xC of
/// `gpAnimBlendClump`) = `delta - curr` (+ `loop` when any looped), key frame `t = T - delta + bonePos`.
#[hook(addr = 0x4D1A50, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackSkinnedWith3dVelocityExtraction", expect = "83 EC 64 53 55 56 57 8B F8",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "the intro cutscene's actors")]
pub fn frame_update_skinned_with_3d_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    velocity_3d(data, fd, false);
}

/// `FrameUpdateCallBackWithVelocityExtractionCompressedSkinned(c, fd)` (0x4D1DB0, `c` in EAX, `fd` on the stack,
/// cdecl): the body of the 3D variant (0x4D1A50: x, y and z, no quaternion sign test) on compressed nodes
/// (`GetCurrentTranslationCompressed` 0x4CFE60, `UpdateCompressed` 0x4D08D0, `GetEndTranslationCompressed`
/// 0x4D0000); its partial sum takes every association with the partial flag (+0x2E bit 4, the 0x400 ones too).
#[hook(addr = 0x4D1DB0, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackWithVelocityExtractionCompressedSkinned", expect = "83 EC 64 53 55 56 8B F0",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "compressed animations with velocity extraction (the intro's peds)")]
pub fn frame_update_compressed_with_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    velocity_3d(data, fd, true);
}

/// The partial blend sum of 0x4D1DB0 / 0x4D2E40: associations with the partial flag (+0x2E bit 4); the first node
/// pointer is not null-checked.
fn partial_blend(data: GPtr<u8>) -> f32 {
    let mut partial = 0f32;
    if rd::<u32>(data, 0) != 0 {
        let mut p = data.byte_add(4);
        loop {
            let n = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            if n.seq().is_some() {
                let a = n.blend_assoc().get();
                if (rd::<u8>(a.ptr(), 0x2E) >> 4) & 1 != 0 {
                    partial = add(a.blend_amount().read(), partial);
                }
            }
            p = p.byte_add(4);
            if rd::<u32>(p, 0) == 0 {
                break;
            }
        }
    }
    partial
}

/// The shared body of 0x4D1A50 (uncompressed) and 0x4D1DB0 (compressed).
fn velocity_3d(data: GPtr<u8>, fd: AnimBlendFrameData, compressed: bool) {
    let kf = fd.key_frame().get().ptr();
    let partial = if compressed { partial_blend(data) } else { partial_blend_no_add(data) };
    let mut curr = [0f32; 3];
    let mut delta = [0f32; 3];
    let mut lp = [0f32; 3];
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut any_looped = false;
    let mut t = [0f32; 3];
    let tp = GPtr::from_raw(t.as_mut_ptr()).cast::<u8>();
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        let seq = node.seq().get().ptr();
        if !seq.is_null()
            && AnimBlendSequence::from(seq).flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION)
            && (rd::<u8>(node.blend_assoc().get().ptr(), 0x2E) >> 6) & 1 != 0
        {
            let w = x(one()).fsub_m(partial).to_f32();
            if compressed {
                node_get_current_translation_compressed(node.ptr(), tp, w);
            } else {
                node_get_current_translation(node.ptr(), tp, w);
            }
            for i in 0..3 {
                curr[i] = add(t[i], curr[i]);
            }
        }
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        if node.seq().is_some() {
            let w = x(one()).fsub_m(partial).to_f32();
            let mut q = [0f32; 4];
            let qp = GPtr::from_raw(q.as_mut_ptr()).cast();
            let looped = if compressed { node_update_compressed(node.ptr(), tp, qp, w) } else { node_update(node.ptr(), tp, qp, w) };
            for i in 0..4 {
                qsum[i] = add(q[i], qsum[i]);
            }
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            if (rd::<u8>(node.seq().get().ptr(), 4) >> 1) & 1 != 0 {
                for i in 0..3 {
                    tsum[i] = add(t[i], tsum[i]);
                }
                if (rd::<u8>(node.blend_assoc().get().ptr(), 0x2E) >> 6) & 1 != 0 {
                    for i in 0..3 {
                        delta[i] = add(t[i], delta[i]);
                    }
                    any_looped |= looped != 0;
                    if looped != 0 {
                        if compressed {
                            node_get_end_translation_compressed(node.ptr(), tp, w);
                        } else {
                            node_get_end_translation(node.ptr(), tp, w);
                        }
                        for i in 0..3 {
                            lp[i] = add(t[i], lp[i]);
                        }
                    }
                }
            }
        }
        let node = rd::<GPtr<u8>>(p, 0);
        wr::<u32>(p, 0, node.addr() as u32 + 0x18);
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_ORIENTATION) {
        quat_normalise(GPtr::from_raw(qsum.as_mut_ptr()).cast());
        for (i, v) in qsum.iter().enumerate() {
            wr::<f32>(kf, i as isize * 4, *v);
        }
    }
    if fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        return;
    }
    let clump = g::<GPtr<u8>>(ANIM_BLEND_CLUMP).read();
    let ped = rd::<GPtr<u8>>(clump, 0xC);
    for i in 0..3 {
        wr::<f32>(ped, 4 * i as isize, x(delta[i]).fsub_m(curr[i]).to_f32());
    }
    if any_looped {
        let ped = rd::<GPtr<u8>>(clump, 0xC);
        for i in 0..3 {
            let o = 4 * i as isize;
            wr::<f32>(ped, o, add(lp[i], rd::<f32>(ped, o)));
        }
    }
    for i in 0..3 {
        wr::<f32>(kf, 0x10 + 4 * i as isize, x(tsum[i]).fsub_m(delta[i]).to_f32());
    }
    for i in 0..3 {
        let o = 0x10 + 4 * i as isize;
        wr::<f32>(kf, o, add(rd::<f32>(fd.ptr(), 4 + 4 * i as isize), rd::<f32>(kf, o)));
    }
}

/// `FrameUpdateCallBackCompressedSkinned(AnimBlendFrameData* fd, void* data)` (0x4D2E40, cdecl): as
/// [`frame_update_skinned`] with compressed nodes. With velocity (`wants_velocity`, flag bit 4 not tested): the
/// compressed velocity-extraction variant (0x4D1DB0). Else the partial blend sum (the update data's word set:
/// associations with the partial flag, +0x2E bit 4; the first node pointer not null-checked); each node with a
/// sequence: `UpdateCompressed(t, q, f32(1 - partial))` (0x4D08D0), with a translation `T += t` and `blendT +=`
/// the association's blend; `Q += q` or `Q -= q` by the sign of the dot product; each node pointer advances by one
/// node. Unless flag bit 1 the normalised quaternion; unless bit 2 key frame `t = T·blendT + (1 - blendT)·bonePos`.
#[hook(addr = 0x4D2E40, conv = cdecl, name = "RpAnimBlend::FrameUpdateCallBackCompressedSkinned", expect = "83 EC 3C 55 8B 6C 24 44 F6 45 00 08",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "compressed animations (the intro's peds)")]
pub fn frame_update_compressed_skinned(fd: AnimBlendFrameData, data: GPtr<u8>) {
    if wants_velocity(fd) {
        compressed_with_velocity(data, fd.ptr());
        return;
    }
    let kf = fd.key_frame().get().ptr();
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut blend_t = 0f32;
    let partial = partial_blend(data);
    let mut p = data.byte_add(4);
    loop {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        if node.seq().is_some() {
            let mut t = [0f32; 3];
            let mut q = [0f32; 4];
            let w = x(one()).fsub_m(partial).to_f32();
            node_update_compressed(node.ptr(), GPtr::from_raw(t.as_mut_ptr()).cast(), GPtr::from_raw(q.as_mut_ptr()).cast(), w);
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            let seq = node.seq().get();
            if seq.flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) {
                for i in 0..3 {
                    tsum[i] = add(t[i], tsum[i]);
                }
                blend_t = add(rd::<f32>(node.blend_assoc().get().ptr(), 0x18), blend_t);
            }
            let dot = x(q[3]).fmul_m(qsum[3]).fadd(x(q[2]).fmul_m(qsum[2])).fadd(x(q[1]).fmul_m(qsum[1])).fadd(x(q[0]).fmul_m(qsum[0]));
            if dot.fcom(zero()).test_parity(5) {
                for i in 0..4 {
                    qsum[i] = add(q[i], qsum[i]);
                }
            } else {
                for i in 0..4 {
                    qsum[i] = x(qsum[i]).fsub_m(q[i]).to_f32();
                }
            }
        }
        let node = rd::<GPtr<u8>>(p, 0);
        wr::<u32>(p, 0, node.addr() as u32 + 0x18);
        p = p.byte_add(4);
        if rd::<u32>(p, 0) == 0 {
            break;
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_ORIENTATION) {
        quat_normalise(GPtr::from_raw(qsum.as_mut_ptr()).cast());
        for (i, v) in qsum.iter().enumerate() {
            wr::<f32>(kf, i as isize * 4, *v);
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        apply_translation(fd, kf, tsum, blend_t);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_QUATERNION_NORMALISE,
    HOOK_FRAME_UPDATE_SKINNED,
    HOOK_FRAME_UPDATE_OFFSCREEN,
    HOOK_FRAME_UPDATE_SKINNED_WITH_VELOCITY,
    HOOK_FRAME_UPDATE_SKINNED_WITH_3D_VELOCITY,
    HOOK_FRAME_UPDATE_COMPRESSED_SKINNED,
    HOOK_FRAME_UPDATE_COMPRESSED_WITH_VELOCITY,
];
