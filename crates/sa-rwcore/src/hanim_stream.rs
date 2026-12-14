//! RpHAnim frame stream read and the RtAnim interpolator create / destroy (STD-6, batch `std6-rw-1`).
//! Ported from the 1.0 US bytes (0x7C4A00, 0x7CD520, 0x7CD590).
//!
//! RpHAnim frame extension (`frame + [0xC9B8C8]`): +0 id, +4 hierarchy. `RpHAnimHierarchy` (0x24, from
//! the freelist `[0xC9B8CC]`): +0 flags, +4 numNodes, +8 matrices (16-aligned), +0xC the unaligned
//! allocation, +0x10 node info (0x10 each: +0 id, +4 index, +8 flags, +0xC frame), +0x14 parent frame,
//! +0x18 parent hierarchy, +0x1C root parent offset, +0x20 current interpolator.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::anim::{ANIM_SCHEMES, ANIM_SCHEME_COUNT, HANIM_FREELIST, hanim_ext};
use crate::common::{p8, rw_free, rw_malloc, rw_memory_alloc, wr};
use crate::views::{
    RpHAnimFrameExtension, RpHAnimHierarchy, RpHAnimNodeInfo, RtAnimAnimation, RtAnimInterpFrameHeader, RtAnimInterpolator,
    RtAnimInterpolatorInfo, RtAnimKeyFrameHeader,
};

use crate::bindings::{read_int32, read_real};
use crate::bindings::interpolator_create as interpolator_create_call;
orig! {
    /// A key-frame interpolate callback `cb(out, in1, in2, time, customData)`
    fn call_interpolate_cb(f: u32, out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, t: f32, custom: u32) = cdecl dyn => unported;
    /// A scheme's stream read callback `cb(stream, anim)` (+0x20)
    fn call_scheme_cb2(f: u32, a: u32, b: u32) -> u32 = cdecl dyn => unported;
}

/// The interpolated frames follow the interpolator's header.
const INTERP_FRAMES: isize = RtAnimInterpolator::SIZE as isize;

/// The interpolator's key-frame callbacks (apply, blend, interpolate, add) from its scheme.
fn copy_key_frame_callbacks(it: RtAnimInterpolator, info: RtAnimInterpolatorInfo) {
    it.key_frame_apply_cb().write(info.key_frame_apply_cb().read());
    it.key_frame_blend_cb().write(info.key_frame_blend_cb().read());
    it.key_frame_interpolate_cb().write(info.key_frame_interpolate_cb().read());
    it.key_frame_add_cb().write(info.key_frame_add_cb().read());
}

/// `RtAnimInterpolatorCreate(numNodes, keyFrameSize)` (0x7CD520): `RwMalloc(numNodes * keyFrameSize +
/// 0x4C, 0x3001B)` (unchecked); +0x2C numNodes, +0x24 / +0x20 keyFrameSize, +0x14 -1.0f, +0x28 -1,
/// +0x38 itself, every other word of the 0x4C header 0.
#[hook(addr = 0x7CD520, conv = cdecl, name = "RtAnimInterpolatorCreate", expect = "56 8B 74 24 0C 57",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn rt_anim_interpolator_create(num_nodes: i32, key_frame_size: i32) -> GPtr<u8> {
    let p = rw_malloc((num_nodes.wrapping_mul(key_frame_size) as u32).wrapping_add(INTERP_FRAMES as u32), 0x3001B);
    let it = RtAnimInterpolator::from(p);
    it.num_nodes().write(num_nodes);
    it.current_interp_key_frame_size().write(key_frame_size);
    it.max_interp_key_frame_size().write(key_frame_size);
    it.current_anim().bits().write(0);
    it.next_frame().bits().write(0);
    it.current_time().bits().write(0);
    it.anim_callback().write(0);
    it.anim_callback_time().bits().write(0xBF80_0000);
    it.anim_callback_data().bits().write(0);
    it.anim_loop_callback().write(0);
    it.anim_loop_callback_data().bits().write(0);
    it.current_anim_key_frame_size().write(-1);
    it.is_sub_interpolator().write(0);
    it.offset_in_parent().write(0);
    it.parent_animation().bits().write(p.addr() as u32);
    it.key_frame_apply_cb().write(0);
    it.key_frame_interpolate_cb().write(0);
    it.key_frame_blend_cb().write(0);
    it.key_frame_add_cb().write(0);
    p
}

/// `RtAnimInterpolatorDestroy(interp)` (0x7CD590): `RwFree(interp)` (tail jump).
#[hook(addr = 0x7CD590, conv = cdecl, name = "RtAnimInterpolatorDestroy", expect = "8B 0D 24 7B C9 00 FF A1 38 01 00 00",
       route = "L2", hazards = "heap-writes")]
pub fn rt_anim_interpolator_destroy(interp: GPtr<u8>) {
    rw_free(interp);
}

/// `cb_HANIMPLUGIN_RwFrame_StreamRead(stream, length, frame, offset, size)` (0x7C4A00): version
/// (`RwStreamReadInt32`, must be 0x100, else NULL), the id into the extension, numNodes (read into the
/// original's `frame` argument slot; `<= 0` returns the stream with no hierarchy), flags, keyFrameSize
/// (each read failing returns NULL). The hierarchy comes from the freelist (hint 0x3011E) and is
/// zeroed (9 words, before the NULL check); NULL stores NULL and returns the stream. Otherwise +0x20
/// `RtAnimInterpolatorCreate(numNodes, keyFrameSize)`, +0 flags, +0x14 frame, +4 numNodes, +0x18 itself;
/// flag 2: no matrices (+8 = +0xC = 0), else `RwMalloc(numNodes * 64 + 15)` at +0xC and its 16-aligned
/// address at +8; node info `RwMalloc(numNodes * 16)` at +0x10, each node's id, index, flags read
/// (a failure returns NULL, the hierarchy not attached) and frame 0. The extension's +4 = hierarchy.
#[hook(addr = 0x7C4A00, conv = cdecl, name = "cb_HANIMPLUGIN_RwFrame_StreamRead", expect = "83 EC 0C A1 C8 B8 C9 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn hanim_frame_stream_read(s: GPtr<u8>, _len: i32, frame: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let ext = RpHAnimFrameExtension::from(hanim_ext(frame));
    let mut words = [0i32; 4];
    let w = |i: usize, w: &mut [i32; 4]| GPtr::from_raw(&mut w[i] as *mut i32).cast::<u8>();
    if read_int32(s, w(0, &mut words), 4).is_null() {
        return GPtr::NULL;
    }
    if words[0] != 0x100 {
        return GPtr::NULL;
    }
    if read_int32(s, ext.id().ptr().cast(), 4).is_null() {
        return GPtr::NULL;
    }
    if read_int32(s, w(1, &mut words), 4).is_null() {
        return GPtr::NULL;
    }
    let num_nodes = words[1];
    if num_nodes <= 0 {
        return s;
    }
    if read_int32(s, w(2, &mut words), 4).is_null() {
        return GPtr::NULL;
    }
    if read_int32(s, w(3, &mut words), 4).is_null() {
        return GPtr::NULL;
    }
    let (flags, kfs) = (words[2], words[3]);
    let h = rw_memory_alloc(p8(HANIM_FREELIST.get()), 0x3011E);
    for i in 0..9 {
        wr::<u32>(h, i * 4, 0);
    }
    if !h.is_null() {
        let hier = RpHAnimHierarchy::from(h);
        hier.current_anim().write(interpolator_create_call(num_nodes, kfs).addr() as u32);
        hier.flags().write(flags);
        hier.parent_frame().write(frame.addr() as u32);
        hier.num_nodes().write(num_nodes);
        hier.parent_hierarchy().write(h.addr() as u32);
        if flags & 2 != 0 {
            hier.matrix_array().write(0);
            hier.matrix_array_unaligned().write(0);
        } else {
            let m = rw_malloc(((num_nodes as u32) << 6).wrapping_add(0xF), 0x3011E);
            hier.matrix_array_unaligned().write(m.addr() as u32);
            hier.matrix_array().write((m.addr() as u32).wrapping_add(0xF) & !0xF);
        }
        let nodes = rw_malloc((num_nodes as u32) << 4, 0x3011E);
        hier.node_info().write(nodes.addr() as u32);
        let mut i = 0;
        while i < hier.num_nodes().read() {
            let n = RpHAnimNodeInfo::from(nodes.byte_add(i as isize * RpHAnimNodeInfo::SIZE as isize));
            for field in [n.node_id(), n.node_index(), n.flags()] {
                if read_int32(s, field.ptr().cast(), 4).is_null() {
                    return GPtr::NULL;
                }
            }
            n.frame().write(0);
            i += 1;
        }
    }
    ext.hierarchy().bits().write(h.addr() as u32);
    s
}

/// The RpHAnim extension of a frame.
pub(crate) fn frame_ext(frame: GPtr<u8>) -> RpHAnimFrameExtension {
    RpHAnimFrameExtension::from(hanim_ext(frame))
}

/// `RpHAnimFrameSetHierarchy(frame, hierarchy)` (0x7C5130): the old hierarchy's parent frame (+0x14)
/// cleared, the new one stored and, when non-NULL, its parent frame = `frame`. Returns 1.
#[hook(addr = 0x7C5130, conv = cdecl, name = "RpHAnimFrameSetHierarchy", expect = "8B 54 24 04 A1 C8 B8 C9 00",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_frame_set_hierarchy(frame: GPtr<u8>, h: GPtr<u8>) -> u32 {
    let e = frame_ext(frame);
    let old = p8(e.hierarchy().bits().read());
    if !old.is_null() {
        RpHAnimHierarchy::from(old).parent_frame().write(0);
    }
    e.hierarchy().bits().write(h.addr() as u32);
    if !h.is_null() {
        RpHAnimHierarchy::from(h).parent_frame().write(frame.addr() as u32);
    }
    1
}

/// `RpHAnimFrameGetHierarchy(frame)` (0x7C5160).
#[hook(addr = 0x7C5160, conv = cdecl, name = "RpHAnimFrameGetHierarchy", expect = "8B 44 24 04 8B 0D C8 B8 C9 00 8B 44",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_frame_get_hierarchy(frame: GPtr<u8>) -> u32 {
    frame_ext(frame).hierarchy().bits().read()
}

/// `RpHAnimFrameSetID(frame, id)` (0x7C5170). Returns 1.
#[hook(addr = 0x7C5170, conv = cdecl, name = "RpHAnimFrameSetID", expect = "8B 4C 24 04 8B 15 C8 B8 C9 00",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_frame_set_id(frame: GPtr<u8>, id: i32) -> u32 {
    frame_ext(frame).id().write(id);
    1
}

/// `RpHAnimFrameGetID(frame)` (0x7C5190).
#[hook(addr = 0x7C5190, conv = cdecl, name = "RpHAnimFrameGetID", expect = "8B 44 24 04 8B 0D C8 B8 C9 00 8B 04",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_frame_get_id(frame: GPtr<u8>) -> i32 {
    frame_ext(frame).id().read()
}

/// `RtAnimAnimationDestroy(animation)` (0x7CCF10): `RwFree`, returns 1.
#[hook(addr = 0x7CCF10, conv = cdecl, name = "RtAnimAnimationDestroy", expect = "8B 44 24 04 8B 0D 24 7B C9 00 50",
       route = "L2", hazards = "heap-writes")]
pub fn rt_anim_animation_destroy(anim: GPtr<u8>) -> u32 {
    rw_free(anim);
    1
}

/// `RtAnim::RtAnimInterpolatorSetCurrentAnim(interp, anim)` (0x7CD5A0): the animation and time 0, the
/// scheme's interpolated / stored key-frame sizes (+0x24 / +0x28) and callbacks (+0x3C..+0x48); every
/// node's interpolated frame (`+0x4C + i * size`) is `interpolate(frame i, frame n + i, 0.0, custom
/// data)` with its previous / next frame pointers set to frames i and n + i; the next frame to use
/// (+8) is frame 2n. Returns 1.
#[hook(addr = 0x7CD5A0, conv = cdecl, name = "RtAnim::RtAnimInterpolatorSetCurrentAnim", expect = "53 8B 5C 24 0C 55 56",
       route = "L2", hazards = "none", recs = "new-game")]
pub fn rt_anim_interpolator_set_current_anim(it: GPtr<u8>, anim: GPtr<u8>) -> u32 {
    let (interp, a) = (RtAnimInterpolator::from(it), RtAnimAnimation::from(anim));
    interp.current_anim().bits().write(anim.addr() as u32);
    interp.current_time().bits().write(0);
    let info = RtAnimInterpolatorInfo::from(a.interp_info().read());
    interp.current_interp_key_frame_size().write(info.interp_key_frame_size().read());
    interp.current_anim_key_frame_size().write(info.anim_key_frame_size().read());
    copy_key_frame_callbacks(interp, info);
    let mut i = 0i32;
    while i < interp.num_nodes().read() {
        let n = interp.num_nodes().read();
        let kfs = interp.current_anim_key_frame_size().read();
        let frames = a.frames().bits().read();
        let custom = a.custom_data().bits().read();
        let first = p8(frames.wrapping_add(kfs.wrapping_mul(i) as u32));
        let second = p8(frames.wrapping_add((n + i).wrapping_mul(kfs) as u32));
        let out = it.byte_add(INTERP_FRAMES + interp.current_interp_key_frame_size().read().wrapping_mul(i) as isize);
        call_interpolate_cb(interp.key_frame_interpolate_cb().read(), out, first, second, 0.0, custom);
        i += 1;
    }
    let n = interp.num_nodes().read();
    let kfs = interp.current_anim_key_frame_size().read() as u32;
    let mut prev = a.frames().bits().read();
    let mut nxt = prev.wrapping_add(kfs.wrapping_mul(n as u32));
    let mut out = it.byte_add(INTERP_FRAMES);
    for _ in 0..n.max(0) {
        let frame = RtAnimInterpFrameHeader::from(out);
        frame.key_frame1().bits().write(prev);
        frame.key_frame2().bits().write(nxt);
        out = out.byte_add(interp.current_interp_key_frame_size().read() as isize);
        prev = prev.wrapping_add(interp.current_anim_key_frame_size().read() as u32);
        nxt = nxt.wrapping_add(interp.current_anim_key_frame_size().read() as u32);
    }
    let n2 = (interp.num_nodes().read().wrapping_mul(interp.current_anim_key_frame_size().read())) as u32;
    interp.next_frame().bits().write(a.frames().bits().read().wrapping_add(n2 * 2));
    1
}

/// The scheme lookup of `RtAnimGetInterpolatorInfo` (inlined in its callers): the first of the
/// `[0xC97900]` schemes (0x30 each from 0xC9B920) whose +0 type id is `ty`, else
/// `RwErrorSet({0x1B7, _rwerror(2)})` and null.
pub(crate) fn interpolator_info(ty: u32) -> GPtr<u8> {
    let count = ANIM_SCHEME_COUNT.get();
    let schemes = ANIM_SCHEMES.ptr().addr() as u32;
    for i in 0..count.max(0) {
        let info = p8(schemes + i as u32 * RtAnimInterpolatorInfo::SIZE as u32);
        if RtAnimInterpolatorInfo::from(info).type_id().read() as u32 == ty {
            return info;
        }
    }
    crate::anim::anim_error(2);
    GPtr::NULL
}

/// `RtAnimGetInterpolatorInfo(typeID)` (0x7CCDE0): [`interpolator_info`].
#[hook(addr = 0x7CCDE0, conv = cdecl, name = "RtAnimGetInterpolatorInfo", expect = "8B 15 00 79 C9 00 83 EC 08",
       route = "L2", hazards = "none")]
pub fn rt_anim_get_interpolator_info(ty: u32) -> GPtr<u8> {
    interpolator_info(ty)
}

/// `RtAnimAnimationStreamRead(RwStream*)` (0x7CD220): version (int32, must be 0x100, else null), type id
/// (int32), its scheme (`RtAnimGetInterpolatorInfo`, inlined; unknown: null), frame count and flags (int32),
/// duration (real); any failed read gives null. The scheme is looked up a second time (inlined again) before the
/// animation is made: `RwMalloc(keyFrameSize (+8) * frames + customDataSize (+0x2C) + 0x18, 0x3001B)`
/// (unchecked); +0 scheme, +4 frames, +8 flags, +0xC duration, +0x10 the key frames (+0x18), +0x14 the custom
/// data after them (null for a size <= 0, signed); then the scheme's stream read (+0x20, `(stream, anim)`,
/// result ignored). Returns the animation.
#[hook(addr = 0x7CD220, conv = cdecl, name = "RtAnimAnimationStreamRead", expect = "83 EC 20 8D 44 24 04",
       route = "L2", hazards = "heap-writes")]
pub fn rt_anim_animation_stream_read(stream: GPtr<u8>) -> GPtr<u8> {
    let mut version = 0u32;
    if read_int32(stream, GPtr::from_raw(&mut version).cast(), 4).is_null() || version != 0x100 {
        return GPtr::NULL;
    }
    let mut ty = 0u32;
    if read_int32(stream, GPtr::from_raw(&mut ty).cast(), 4).is_null() {
        return GPtr::NULL;
    }
    let scheme = interpolator_info(ty);
    if scheme.is_null() {
        return GPtr::NULL;
    }
    let (mut frames, mut flags, mut duration) = (0u32, 0u32, 0u32);
    if read_int32(stream, GPtr::from_raw(&mut frames).cast(), 4).is_null()
        || read_int32(stream, GPtr::from_raw(&mut flags).cast(), 4).is_null()
        || read_real(stream, GPtr::from_raw(&mut duration).cast(), 4).is_null()
    {
        return GPtr::NULL;
    }
    let info = interpolator_info(ty);
    if info.is_null() {
        return GPtr::NULL;
    }
    const HEADER_SIZE: u32 = RtAnimAnimation::SIZE as u32;
    let i = RtAnimInterpolatorInfo::from(info);
    let keys = (i.anim_key_frame_size().read() as u32).wrapping_mul(frames);
    let anim = rw_malloc(keys.wrapping_add(i.custom_data_size().read() as u32).wrapping_add(HEADER_SIZE), 0x3001B);
    let a = RtAnimAnimation::from(anim);
    a.duration().bits().write(duration);
    a.num_frames().write(frames as i32);
    a.flags().write(flags as i32);
    a.interp_info().write(info);
    let first = anim.addr() as u32 + HEADER_SIZE;
    a.frames().bits().write(first);
    if i.custom_data_size().read() > 0 {
        a.custom_data().bits().write((i.anim_key_frame_size().read() as u32).wrapping_mul(frames).wrapping_add(first));
    } else {
        a.custom_data().bits().write(0);
    }
    call_scheme_cb2(RtAnimInterpolatorInfo::from(scheme).key_frame_stream_read_cb().read(), stream.addr() as u32, anim.addr() as u32);
    anim
}

/// `RtAnimAnimationGetNumNodes(RtAnimAnimation*)` (0x7CD4F0): the key frames (scheme +8 bytes each, from +0x10)
/// counted from the first while their previous-frame pointer (+0) is not the first frame: the leading frames
/// that start a node.
#[hook(addr = 0x7CD4F0, conv = cdecl, name = "RtAnimAnimationGetNumNodes", expect = "8B 4C 24 04 56 57",
       route = "L2", hazards = "none")]
pub fn rt_anim_animation_get_num_nodes(anim: GPtr<u8>) -> i32 {
    let a = RtAnimAnimation::from(anim);
    let size = RtAnimInterpolatorInfo::from(a.interp_info().read()).anim_key_frame_size().read() as u32;
    let first = a.frames().bits().read();
    let prev_of = |kf: u32| RtAnimKeyFrameHeader::from(p8(kf)).prev_frame().bits().read();
    let mut kf = first;
    let mut n = 0i32;
    if prev_of(kf) == first {
        return 0;
    }
    loop {
        let prev = prev_of(kf.wrapping_add(size));
        kf = kf.wrapping_add(size);
        n = n.wrapping_add(1);
        if prev == first {
            return n;
        }
    }
}

/// `RtAnimInterpolatorAddAnimTime(RtAnimInterpolator*, RwReal time)` (0x7CD8D0). A time not above 0 does
/// nothing. The callback (+0xC, data +0x10) fires when the current time (+4) was below the callback time (+0x14)
/// and `cur + time` is not; `cur + time` (x87) is stored. Past the duration (anim +0xC) it is wound back by the
/// duration until it is not above it (each step also fires the callback when the wound time is not below the
/// callback time), stored, the animation restarted (`RtAnimInterpolatorSetCurrentAnim`, which resets the time)
/// and the time stored again; a looped run fires the loop callback (+0x18, data +0x1C) at the end. Without a next
/// frame (+8) the animation is restarted the same way. Then, while the next frame lies before the end (anim
/// frames +0x10 + frames +4 * key frame size +0x28) and its previous frame's time (+4) is not above the current
/// time, the node (from the 0x4C header, +0x24 bytes each, the search index kept across frames and wrapping at the
/// node count +0x2C) whose second frame (+4) is that previous frame moves on (first = second, second = next) and
/// the next frame advances. Each node is interpolated (+0x44: `(node, first, second, time, anim custom data
/// +0x14)`). A callback returning 0 is cleared. Returns 1.
#[hook(addr = 0x7CD8D0, conv = cdecl, name = "RtAnimInterpolatorAddAnimTime", expect = "D9 44 24 08 D8 1D 50 8B 85 00",
       route = "L2", hazards = "none")]
pub fn rt_anim_interpolator_add_anim_time(it: GPtr<u8>, time: f32) -> u32 {
    let t = X87::from_f32(time);
    if t.fcom(X87::from_f32(0.0)).test_any(0x41) {
        return 1;
    }
    let interp = RtAnimInterpolator::from(it);
    let time_now = interp.current_time();
    let anim = p8(interp.current_anim().bits().read());
    let a = RtAnimAnimation::from(anim);
    let cb_time = interp.anim_callback_time().read();
    let duration = a.duration().read();
    let nodes = interp.num_nodes().read();
    let mut looped = false;
    let cur = X87::from_f32(time_now.read());
    let mut fire = !cur.fcom(X87::from_f32(cb_time)).test_parity(5)
        && !t.fadd_m(time_now.read()).fcom(X87::from_f32(cb_time)).c0();
    let mut now = t.fadd_m(time_now.read());
    time_now.write(now.to_f32());
    if !now.fcom(X87::from_f32(duration)).test_any(0x41) {
        looped = true;
        loop {
            now = now.fsub_m(duration);
            fire |= !now.fcom(X87::from_f32(cb_time)).c0();
            if now.fcom(X87::from_f32(duration)).test_any(0x41) {
                break;
            }
        }
        time_now.write(now.to_f32());
        crate::bindings::interpolator_set_current_anim(it, anim);
        time_now.write(now.to_f32());
    }
    let next = interp.next_frame().bits();
    if next.read() == 0 {
        let keep = X87::from_f32(time_now.read());
        crate::bindings::interpolator_set_current_anim(it, anim);
        time_now.write(keep.to_f32());
    }
    let anim_kfs = interp.current_anim_key_frame_size();
    let end = (a.num_frames().read() as u32)
        .wrapping_mul(anim_kfs.read() as u32)
        .wrapping_add(a.frames().bits().read());
    let mut idx = 0i32;
    while next.read() < end {
        let prev = RtAnimKeyFrameHeader::from(p8(next.read())).prev_frame().read();
        if !X87::from_f32(RtAnimKeyFrameHeader::from(prev).time().read()).fcom(X87::from_f32(time_now.read())).test_any(0x41) {
            break;
        }
        let node = loop {
            let n = p8((interp.current_interp_key_frame_size().read().wrapping_mul(idx) as u32)
                .wrapping_add(it.addr() as u32 + INTERP_FRAMES as u32));
            idx += 1;
            if idx >= nodes {
                idx = 0;
            }
            if RtAnimInterpFrameHeader::from(n).key_frame2().bits().read() == prev.addr() as u32 {
                break RtAnimInterpFrameHeader::from(n);
            }
        };
        node.key_frame1().bits().write(node.key_frame2().bits().read());
        node.key_frame2().bits().write(next.read());
        next.write(next.read().wrapping_add(anim_kfs.read() as u32));
    }
    let mut node = it.byte_add(INTERP_FRAMES);
    for _ in 0..nodes.max(0) {
        let a = RtAnimAnimation::from(p8(interp.current_anim().bits().read()));
        let frame = RtAnimInterpFrameHeader::from(node);
        call_interpolate_cb(
            interp.key_frame_interpolate_cb().read(),
            node,
            p8(frame.key_frame1().bits().read()),
            p8(frame.key_frame2().bits().read()),
            time_now.read(),
            a.custom_data().bits().read(),
        );
        node = node.byte_add(interp.current_interp_key_frame_size().read() as isize);
    }
    let (cb, loop_cb) = (interp.anim_callback(), interp.anim_loop_callback());
    if fire && cb.read() != 0 && call_scheme_cb2(cb.read(), it.addr() as u32, interp.anim_callback_data().bits().read()) == 0 {
        cb.write(0);
    }
    if looped
        && loop_cb.read() != 0
        && call_scheme_cb2(loop_cb.read(), it.addr() as u32, interp.anim_loop_callback_data().bits().read()) == 0
    {
        loop_cb.write(0);
    }
    1
}

/// `RtAnimInterpolatorSetKeyFrameCallBacks(interp, typeID)` (0x7CD660): the scheme's four callbacks
/// (`RtAnimGetInterpolatorInfo`, inlined; else its error and 0). Returns 1.
#[hook(addr = 0x7CD660, conv = cdecl, name = "RtAnimInterpolatorSetKeyFrameCallBacks", expect = "8B 15 00 79 C9 00 83 EC 08 33 C0 56",
       route = "L2", hazards = "none")]
pub fn rt_anim_interpolator_set_key_frame_callbacks(it: GPtr<u8>, ty: u32) -> u32 {
    let info = interpolator_info(ty);
    if info.is_null() {
        return 0;
    }
    copy_key_frame_callbacks(RtAnimInterpolator::from(it), RtAnimInterpolatorInfo::from(info));
    1
}

/// `RtAnimInterpolatorSetAnimLoopCallBack(interp, cb, data)` (0x7CD6F0): +0x18 / +0x1C. Returns
/// the interpolator.
#[hook(addr = 0x7CD6F0, conv = cdecl, name = "RtAnimInterpolatorSetAnimLoopCallBack", expect = "8B 44 24 04 8B 4C 24 08 8B 54 24 0C 89 48 18",
       route = "L1-pure", hazards = "none")]
pub fn rt_anim_interpolator_set_anim_loop_callback(it: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let interp = RtAnimInterpolator::from(it);
    interp.anim_loop_callback().write(cb);
    interp.anim_loop_callback_data().bits().write(data);
    it
}

/// `RtAnimInterpolatorSetAnimCallBack(interp, cb, time, data)` (0x7CD710): +0xC callback, +0x14 time,
/// +0x10 data. Returns the interpolator.
#[hook(addr = 0x7CD710, conv = cdecl, name = "RtAnimInterpolatorSetAnimCallBack", expect = "8B 44 24 04 8B 4C 24 08 8B 54 24 0C 89 48 0C",
       route = "L1-pure", hazards = "none")]
pub fn rt_anim_interpolator_set_anim_callback(it: GPtr<u8>, cb: u32, time: u32, data: u32) -> GPtr<u8> {
    let interp = RtAnimInterpolator::from(it);
    interp.anim_callback().write(cb);
    interp.anim_callback_time().bits().write(time);
    interp.anim_callback_data().bits().write(data);
    it
}

/// `RtAnimInterpolatorCopy(dst, src)` (0x7CD730): the interpolated frames (`dst` count x size bytes).
/// Returns 1.
#[hook(addr = 0x7CD730, conv = cdecl, name = "RtAnimInterpolatorCopy", expect = "8B 44 24 04 8B 54 24 08 56 57",
       route = "L1-pure", hazards = "none")]
pub fn rt_anim_interpolator_copy(dst: GPtr<u8>, src: GPtr<u8>) -> u32 {
    let d = RtAnimInterpolator::from(dst);
    let n = (d.num_nodes().read() as u32).wrapping_mul(d.current_interp_key_frame_size().read() as u32);
    for k in 0..n as isize {
        Field::<u8>::at(dst.byte_add(INTERP_FRAMES + k)).write(Field::<u8>::at(src.byte_add(INTERP_FRAMES + k)).read());
    }
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_RT_ANIM_INTERPOLATOR_ADD_ANIM_TIME, HOOK_RT_ANIM_ANIMATION_GET_NUM_NODES, HOOK_RT_ANIM_GET_INTERPOLATOR_INFO, HOOK_RT_ANIM_ANIMATION_STREAM_READ, HOOK_RT_ANIM_INTERPOLATOR_CREATE, HOOK_RT_ANIM_INTERPOLATOR_DESTROY, HOOK_HANIM_FRAME_STREAM_READ, HOOK_RP_HANIM_FRAME_SET_HIERARCHY, HOOK_RP_HANIM_FRAME_GET_HIERARCHY, HOOK_RP_HANIM_FRAME_SET_ID, HOOK_RP_HANIM_FRAME_GET_ID, HOOK_RT_ANIM_ANIMATION_DESTROY, HOOK_RT_ANIM_INTERPOLATOR_SET_CURRENT_ANIM, HOOK_RT_ANIM_INTERPOLATOR_SET_KEY_FRAME_CALLBACKS, HOOK_RT_ANIM_INTERPOLATOR_SET_ANIM_LOOP_CALLBACK, HOOK_RT_ANIM_INTERPOLATOR_SET_ANIM_CALLBACK, HOOK_RT_ANIM_INTERPOLATOR_COPY];
