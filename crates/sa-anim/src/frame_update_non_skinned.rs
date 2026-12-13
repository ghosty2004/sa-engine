//! `RpAnimBlend::FrameUpdateCallBackNonSkinned` (batch `samp-rw-2`; catalogue subsystem RW) and its compressed and
//! velocity-extraction variants (batch `intro2-1`: 0x4D32D0, 0x4D2450, 0x4D27F0), ported from the 1.0 US
//! bytes with the original's x87 evaluation order (f32 at every `fstp dword`). The layouts are those of
//! `frame_update` (STD-7). Unverified (docs/verify/HOWTO.md).

#![allow(clippy::needless_range_loop)]

use crate::views::AnimBlendNode;
use sa_core::view::View;
use crate::views::AnimBlendFrameDataFlags;
use crate::views::AnimBlendFrameData;
use crate::views::AnimBlendClumpData;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::AnimBlendSequenceFlags;
use crate::views::AnimBlendSequence;

use crate::bindings::node_get_current_translation;
use crate::bindings::node_get_current_translation_compressed;
use crate::bindings::node_get_end_translation;
use crate::bindings::node_get_end_translation_compressed;
use crate::bindings::node_update;
use crate::bindings::node_update_compressed;
use sa_core::bindings::quat_get;
use sa_core::bindings::rw_matrix_update;
use crate::bindings::quat_normalise;
orig! {
    /// `FrameUpdateCallBackNonSkinnedWithVelocityExtraction(data, fd)` (0x4D2100, `data` in EAX) and the 3D variant
    /// (0x4D2450)
    fn non_skinned_with_velocity(data: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D2100 => frame_update_non_skinned_with_velocity;
    /// `FrameUpdateCallBackWithVelocityExtractionCompressedNonSkinned(data, fd)` (0x4D27F0, `data` in EAX)
    fn compressed_non_skinned_with_velocity(data: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D27F0 => frame_update_compressed_non_skinned_with_velocity;
    fn non_skinned_with_3d_velocity(data: GPtr<u8>, fd: GPtr<u8>) = reg("args = eax stack") 0x4D2450 => frame_update_non_skinned_with_3d_velocity;
}

use sa_core::field::rdata_one as one;
use crate::globals::ANIM_BLEND_CLUMP;
/// `FrameUpdateCallBackNonSkinned(AnimBlendFrameData* fd, void* data)` (0x4D30A0, cdecl). With frame flag bit 3
/// and the clump's ped position (`gpAnimBlendClump` +0xC): the 3D (flag bit 4, 0x4D2450) or planar (0x4D2100)
/// velocity-extraction variant (`data` in EAX). Otherwise, with the frame's matrix `m` = `fd->frame + 0x10`: when
/// the update data's dword is set and the first node is not null, the partial blend sum (the blend amounts of the
/// nodes with a sequence whose association has the partial flag, +0x2E bit 4); when the first node is not null,
/// each node with a sequence: `Update(t, q, f32(1 - partial))`; with a translation in the sequence (+4 bit 1) `T +=
/// t` and `blendT += association blend`; `Q += q` (no sign test, unlike the skinned callback); each node pointer
/// advances by one node. Unless flag bit 1: `m` flags |= 0x20003, `m` := identity rotation with a zero position,
/// `Q.Normalise()`, `Q.Get(m)`. Unless flag bit 2: `m.pos = T + (1 - blendT) * bonePos` (T not scaled by blendT,
/// unlike the skinned callback). Always `RwMatrixUpdate(m)`.
#[hook(addr = 0x4D30A0, conv = cdecl, name = "RpAnimBlend::FrameUpdateCallBackNonSkinned", expect = "83 EC 3C 53 8B 5C 24 44",
       route = "L2", hazards = "heap-writes", recs = "anim-input",
       note = "writes the frame's matrix; the original keeps the partial sum in its fd argument slot")]
pub fn frame_update_non_skinned(fd: AnimBlendFrameData, data: GPtr<u8>) {
    let flags = fd.flags().read().bits();
    if flags & 8 != 0 && AnimBlendClumpData::from(ANIM_BLEND_CLUMP.get()).ped_position().bits().read() != 0 {
        if flags & 0x10 != 0 {
            non_skinned_with_3d_velocity(data, fd.ptr());
        } else {
            non_skinned_with_velocity(data, fd.ptr());
        }
        return;
    }
    non_skinned_body(fd, data, false);
}

/// `FrameUpdateCallBackCompressedNonSkinned(AnimBlendFrameData* fd, void* data)` (0x4D32D0, cdecl): with frame flag
/// bit 3 and the clump's ped position, the compressed velocity-extraction variant (0x4D27F0, `data` in EAX; flag bit
/// 4 not tested); otherwise the body of [`frame_update_non_skinned`] with `UpdateCompressed` (0x4D08D0).
#[hook(addr = 0x4D32D0, conv = cdecl, name = "RpAnimBlend::FrameUpdateCallBackCompressedNonSkinned", expect = "83 EC 3C 53 8B 5C 24 44 8A 03",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "writes the frame's matrix (the intro's objects)")]
pub fn frame_update_compressed_non_skinned(fd: AnimBlendFrameData, data: GPtr<u8>) {
    if fd.flags().read().contains(AnimBlendFrameDataFlags::HAS_VELOCITY) && AnimBlendClumpData::from(ANIM_BLEND_CLUMP.get()).ped_position().bits().read() != 0 {
        compressed_non_skinned_with_velocity(data, fd.ptr());
        return;
    }
    non_skinned_body(fd, data, true);
}

/// The shared body of 0x4D30A0 and 0x4D32D0 (`Update` / `UpdateCompressed`).
fn non_skinned_body(fd: AnimBlendFrameData, data: GPtr<u8>, compressed: bool) {
    let m = fd.key_frame().get().ptr().byte_add(0x10);
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut blend_t = 0f32;
    let mut partial = 0f32;
    if rd::<u32>(data, 0) != 0 && rd::<u32>(data, 4) != 0 {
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
    if rd::<u32>(p, 0) != 0 {
        loop {
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            if node.seq().is_some() {
                let mut t = [0f32; 3];
                let mut q = [0f32; 4];
                let w = x(one()).fsub_m(partial).to_f32();
                let (tp, qp) = (GPtr::from_raw(t.as_mut_ptr()).cast(), GPtr::from_raw(q.as_mut_ptr()).cast());
                if compressed {
                    node_update_compressed(node.ptr(), tp, qp, w);
                } else {
                    node_update(node.ptr(), tp, qp, w);
                }
                let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
                let seq = node.seq().get();
                if seq.flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) {
                    for (s, v) in tsum.iter_mut().zip(t) {
                        *s = x(v).fadd_m(*s).to_f32();
                    }
                    blend_t = x(rd::<f32>(node.blend_assoc().get().ptr(), 0x18)).fadd_m(blend_t).to_f32();
                }
                for (s, v) in qsum.iter_mut().zip(q) {
                    *s = x(v).fadd_m(*s).to_f32();
                }
            }
            let node = rd::<GPtr<u8>>(p, 0);
            wr::<u32>(p, 0, node.addr() as u32 + 0x18);
            p = p.byte_add(4);
            if rd::<u32>(p, 0) == 0 {
                break;
            }
        }
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_ORIENTATION) {
        wr::<u32>(m, 0xC, rd::<u32>(m, 0xC) | 0x20003);
        for o in [0x28, 0x14, 0] {
            wr::<u32>(m, o, 0x3F80_0000);
        }
        for o in [0x10, 8, 4, 0x24, 0x20, 0x18, 0x38, 0x34, 0x30] {
            wr::<u32>(m, o, 0);
        }
        let qp = GPtr::from_raw(qsum.as_mut_ptr()).cast::<u8>();
        quat_normalise(qp);
        quat_get(qp, m);
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        let k = x(one()).fsub_m(blend_t);
        for (i, v) in tsum.into_iter().enumerate() {
            wr::<f32>(m, 0x30 + 4 * i as isize, v);
        }
        for i in 0..3isize {
            let o = 0x30 + 4 * i;
            wr::<f32>(m, o, k.fmul_m(rd::<f32>(fd.ptr(), 4 + 4 * i)).fadd_m(rd::<f32>(m, o)).to_f32());
        }
    }
    rw_matrix_update(m);
}

use crate::frame_update::add;
/// `FrameUpdateCallBackNonSkinnedWith3dVelocityExtraction(data, fd)` (0x4D2450, `data` in EAX, `fd` on the stack,
/// cdecl): the body of the skinned 3D variant (0x4D1A50) on the frame's matrix `m` = `fd->frame + 0x10`. Partial
/// sum: associations with the partial flag (+0x2E bit 4; the first node pointer not null-checked). Pass 1 (pointers
/// not advanced): nodes with a sequence with a translation whose association has velocity extraction (+0x2E bit 6):
/// `GetCurrentTranslation(t, f32(1 - partial))`, `curr += t`. Pass 2 (pointers advanced): `looped = Update(t, q,
/// w)`, `Q += q` (no sign test); with a translation `T += t`, and with velocity extraction `delta += t`, `anyLooped
/// |= looped`, a looped node's `GetEndTranslation(t, w)` into `loop`. Unless flag bit 1: `m` flags |= 0x20003, `m`
/// := identity with a zero position, `Q.Normalise()`, `Q.Get(m)`. Unless bit 2: the ped position (`gpAnimBlendClump`
/// +0xC) = `delta - curr` (+ `loop` when any looped), `m.pos = T - delta + bonePos`. Always `RwMatrixUpdate(m)`.
#[hook(addr = 0x4D2450, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackNonSkinnedWith3dVelocityExtraction", expect = "83 EC 74 53 56 8B F0",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "the intro cutscene's objects; writes the frame's matrix")]
pub fn frame_update_non_skinned_with_3d_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    non_skinned_velocity_3d(data, fd, false);
}

/// `FrameUpdateCallBackWithVelocityExtractionCompressedNonSkinned(data, fd)` (0x4D27F0, `data` in EAX, `fd` on the
/// stack, cdecl): the body of 0x4D2450 on compressed nodes (`GetCurrentTranslationCompressed` 0x4CFE60,
/// `UpdateCompressed` 0x4D08D0, `GetEndTranslationCompressed` 0x4D0000).
#[hook(addr = 0x4D27F0, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackWithVelocityExtractionCompressedNonSkinned", expect = "83 EC 74 53 56 8B F0",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "the intro's objects; writes the frame's matrix")]
pub fn frame_update_compressed_non_skinned_with_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    non_skinned_velocity_3d(data, fd, true);
}

/// `FrameUpdateCallBackNonSkinnedWithVelocityExtraction(data, fd)` (0x4D2100, `data` in EAX, `fd` on the stack,
/// cdecl): the planar velocity extraction on the frame's matrix `m` = `fd->frame + 0x10`. Partial sum as in
/// [`frame_update_non_skinned`] (the first node pointer null-checked). Pass 1 (pointers not advanced): nodes with a
/// sequence with a translation (+4 bit 1) whose association flags word (+0x2E) has bit 6 and not bit 13:
/// `GetCurrentTranslation(t, f32(1 - partial))`, `curr.y += t.y`, and with flag bit 7 `curr.x += t.x`. Pass 2
/// (pointers advanced by 0x18): `looped = Update(t, q, w)`, `Q += q` (no sign test); with a translation and without
/// flag bit 13: `T += t`; with flag bit 6 also `delta.y += t.y`, with bit 7 `delta.x += t.x`, `anyLooped |= looped`,
/// and a looped node's `GetEndTranslation(t, w)` into `loop.y` (and `loop.x` with bit 7). Unless frame flag bit 1:
/// `m` flags |= 0x20003, `m` := identity with a zero position, `Q.Normalise()`, `Q.Get(m)`. Unless bit 2: the ped
/// position's x/y (`gpAnimBlendClump` +0xC) = `delta - curr` (+ `loop` when any looped; z untouched), `m.pos = (T.x -
/// delta.x, T.y - delta.y, T.z)` (no bone position, unlike the 3D variant). Always `RwMatrixUpdate(m)`.
#[hook(addr = 0x4D2100, conv = reg("args = eax stack"), name = "RpAnimBlend::FrameUpdateCallBackNonSkinnedWithVelocityExtraction", expect = "83 EC 68 53 55 56 8B F0",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "the intro's objects with planar velocity extraction; writes the frame's matrix and the ped position")]
pub fn frame_update_non_skinned_with_velocity(data: GPtr<u8>, fd: AnimBlendFrameData) {
    let m = fd.key_frame().get().ptr().byte_add(0x10);
    let mut partial = 0f32;
    if rd::<u32>(data, 0) != 0 && rd::<u32>(data, 4) != 0 {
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
    let (mut curr, mut delta, mut lp) = ([0f32; 2], [0f32; 2], [0f32; 2]);
    let mut tsum = [0f32; 3];
    let mut qsum = [0f32; 4];
    let mut any_looped = 0u8;
    let mut t = [0f32; 3];
    let tp = GPtr::from_raw(t.as_mut_ptr()).cast::<u8>();
    let list = data.byte_add(4);
    let mut p = list;
    while rd::<u32>(p, 0) != 0 {
        let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
        let seq = node.seq().get().ptr();
        if !seq.is_null() && AnimBlendSequence::from(seq).flags_4().byte_intersects(AnimBlendSequenceFlags::HAS_TRANSLATION) {
            let fl = rd::<u16>(node.blend_assoc().get().ptr(), 0x2E);
            if (fl >> 13) & 1 == 0 && (fl >> 6) & 1 != 0 {
                let w = x(one()).fsub_m(partial).to_f32();
                node_get_current_translation(node.ptr(), tp, w);
                curr[1] = add(curr[1], t[1]);
                let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
                if (rd::<u8>(node.blend_assoc().get().ptr(), 0x2E) >> 7) & 1 != 0 {
                    curr[0] = add(curr[0], t[0]);
                }
            }
        }
        p = p.byte_add(4);
    }
    let mut p = list;
    if rd::<u32>(p, 0) != 0 {
        loop {
            let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
            if node.seq().is_some() {
                let w = x(one()).fsub_m(partial).to_f32();
                let mut q = [0f32; 4];
                let qp = GPtr::from_raw(q.as_mut_ptr()).cast();
                let looped = node_update(node.ptr(), tp, qp, w);
                for i in 0..4 {
                    qsum[i] = add(q[i], qsum[i]);
                }
                let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
                if (rd::<u8>(node.seq().get().ptr(), 4) >> 1) & 1 != 0 {
                    let fl = rd::<u16>(node.blend_assoc().get().ptr(), 0x2E);
                    if (fl >> 13) & 1 == 0 {
                        tsum[0] = add(tsum[0], t[0]);
                        tsum[1] = add(tsum[1], t[1]);
                        tsum[2] = add(t[2], tsum[2]);
                        if (fl >> 6) & 1 != 0 {
                            delta[1] = add(delta[1], t[1]);
                            if (fl >> 7) & 1 != 0 {
                                delta[0] = add(delta[0], t[0]);
                            }
                            any_looped |= looped;
                            if looped != 0 {
                                node_get_end_translation(node.ptr(), tp, w);
                                lp[1] = add(lp[1], t[1]);
                                let node = AnimBlendNode::from(rd::<GPtr<u8>>(p, 0));
                                if (rd::<u8>(node.blend_assoc().get().ptr(), 0x2E) >> 7) & 1 != 0 {
                                    lp[0] = add(lp[0], t[0]);
                                }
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
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_ORIENTATION) {
        wr::<u32>(m, 0xC, rd::<u32>(m, 0xC) | 0x20003);
        wr::<u32>(m, 0x28, 0x3F80_0000);
        wr::<u32>(m, 0x14, 0x3F80_0000);
        wr::<u32>(m, 0, 0x3F80_0000);
        for o in [0x10isize, 8, 4, 0x24, 0x20, 0x18, 0x38, 0x34, 0x30] {
            wr::<u32>(m, o, 0);
        }
        let qp = GPtr::from_raw(qsum.as_mut_ptr()).cast::<u8>();
        quat_normalise(qp);
        quat_get(qp, m);
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        let clump = ANIM_BLEND_CLUMP.get();
        wr::<f32>(rd::<GPtr<u8>>(clump, 0xC), 0, x(delta[0]).fsub_m(curr[0]).to_f32());
        wr::<f32>(rd::<GPtr<u8>>(clump, 0xC), 4, x(delta[1]).fsub_m(curr[1]).to_f32());
        if any_looped != 0 {
            let ped = rd::<GPtr<u8>>(clump, 0xC);
            wr::<f32>(ped, 0, add(lp[0], rd::<f32>(ped, 0)));
            let ped = rd::<GPtr<u8>>(clump, 0xC);
            wr::<f32>(ped, 4, add(lp[1], rd::<f32>(ped, 4)));
        }
        wr::<f32>(m, 0x30, x(tsum[0]).fsub_m(delta[0]).to_f32());
        wr::<f32>(m, 0x34, x(tsum[1]).fsub_m(delta[1]).to_f32());
        wr::<f32>(m, 0x38, tsum[2]);
    }
    rw_matrix_update(m);
}

/// The shared body of 0x4D2450 and 0x4D27F0.
fn non_skinned_velocity_3d(data: GPtr<u8>, fd: AnimBlendFrameData, compressed: bool) {
    let m = fd.key_frame().get().ptr().byte_add(0x10);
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
        wr::<u32>(m, 0xC, rd::<u32>(m, 0xC) | 0x20003);
        wr::<u32>(m, 0x28, 0x3F80_0000);
        wr::<u32>(m, 0x14, 0x3F80_0000);
        wr::<u32>(m, 0, 0x3F80_0000);
        for o in [0x10isize, 8, 4, 0x24, 0x20, 0x18, 0x38, 0x34, 0x30] {
            wr::<u32>(m, o, 0);
        }
        let qp = GPtr::from_raw(qsum.as_mut_ptr()).cast::<u8>();
        quat_normalise(qp);
        quat_get(qp, m);
    }
    if !fd.flags().read().contains(AnimBlendFrameDataFlags::KEY_FRAMES_IGNORE_NODE_TRANSLATION) {
        let clump = ANIM_BLEND_CLUMP.get();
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
            wr::<f32>(m, 0x30 + 4 * i as isize, x(tsum[i]).fsub_m(delta[i]).to_f32());
        }
        for i in 0..3 {
            let o = 0x30 + 4 * i as isize;
            wr::<f32>(m, o, add(rd::<f32>(fd.ptr(), 4 + 4 * i as isize), rd::<f32>(m, o)));
        }
    }
    rw_matrix_update(m);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_FRAME_UPDATE_NON_SKINNED,
    HOOK_FRAME_UPDATE_NON_SKINNED_WITH_VELOCITY,
    HOOK_FRAME_UPDATE_NON_SKINNED_WITH_3D_VELOCITY,
    HOOK_FRAME_UPDATE_COMPRESSED_NON_SKINNED,
    HOOK_FRAME_UPDATE_COMPRESSED_NON_SKINNED_WITH_VELOCITY,
];
