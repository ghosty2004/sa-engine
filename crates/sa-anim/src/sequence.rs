//! ANIM: `CAnimBlendSequence` (PORT-ANIM-INPUT), plus the `orig!` declarations the blend modules
//! share. Ported from the 1.0 US bytes (gta-reversed `AnimBlendSequence.cpp` as a reading aid,
//! `docs/re/specs/ANIM/CAnimBlendSequence.deviations.md`). See `docs/arch/anim-input-port.md`.
//!
//! Layout (0xC): +0x0 `m_NameHashKey` / bone tag (int16 in the low word), +0x4 flags byte (bit0
//! HasRotation, bit1 HasTranslation, bit2 IsCompressed, bit3 UsingExternalMemory, bit4
//! IsUsingBoneTag), +0x6 `m_FramesNum` (int16), +0x8 `m_Frames`.
//! Key frames: uncompressed `KeyFrame` 0x14 (quat f32[4] +0, delta time +0x10), `KeyFrameTrans` 0x20
//! (+ translation f32[3] at +0x14); compressed `KeyFrameCompressed` 0xA (quat int16[4] scaled by 4096,
//! time int16 in 1/60 s at +8), `KeyFrameTransCompressed` 0x10 (+ translation int16[3] scaled by 1024
//! at +0xA).

use sa_core::view::View;
use crate::views::AnimBlendSequenceFlags;
use crate::views::AnimBlendSequence;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::orig;
use sa_math::x87::X87;

use crate::common::{at, ftol32, rd, wr, x};

sa_core::globals! {
    list GLOBALS;
}

pub use sa_core::bindings::crt_free as operator_delete;
pub use sa_core::bindings::crt_free_8214bd as crt_free;
pub use sa_core::bindings::eh_vector_ctor;
pub use sa_core::bindings::get_uppercase_key;
pub use sa_core::bindings::memory_free as mem_free;
pub use sa_core::bindings::memory_malloc as mem_malloc;
pub use sa_core::bindings::stricmp;
pub use sa_core::bindings::crt_new as operator_new;
pub use sa_core::bindings::crt_new_821195 as operator_new_array;
orig! {
    /// `CMemoryMgr::MoveMemory(p)` (0x72F500; returns its argument in this build)
    pub fn mem_move_memory(p: GPtr<u8>) -> GPtr<u8> = cdecl 0x72F500 => unported;
    /// CRT `strncpy` (0x8245A0)
    pub fn strncpy(d: GPtr<u8>, s: GPtr<u8>, n: u32) -> GPtr<u8> = cdecl 0x8245A0 => unported;
}

pub const FLAG_ROT: u8 = 1;
pub const FLAG_TRANS: u8 = 2;
pub const FLAG_COMPRESSED: u8 = 4;
pub const FLAG_EXTERNAL: u8 = 8;
pub const FLAG_BONE_TAG: u8 = 0x10;

/// 1/4096 (0x858BFC)
pub const K_INV4096: f32 = f32::from_bits(0x3980_0000);
/// 1/60 (0x859044, 0x3C888889)
pub fn k_inv60() -> f32 {
    f32::from_bits(0x3C88_8889)
}
/// 1/1024 (0x85C6D4)
pub const K_INV1024: f32 = f32::from_bits(0x3A80_0000);

#[inline]
pub fn flags(s: AnimBlendSequence) -> u8 {
    rd::<u8>(s.ptr(), 4)
}
#[inline]
pub fn set_flags(s: AnimBlendSequence, f: u8) {
    wr::<u8>(s.ptr(), 4, f)
}
#[inline]
pub fn num_frames(s: AnimBlendSequence) -> i16 {
    s.frames_num().read() as i16
}
#[inline]
pub fn frames(s: AnimBlendSequence) -> GPtr<u8> {
    s.frames().read()
}

/// `fild` of an int16 times a constant, stored as f32 (the `Uncompress` conversions).
#[inline]
fn unq(v: i16, k: f32) -> f32 {
    X87::from_i32(i32::from(v)).fmul_m(k).to_f32()
}

/// `_ftol(f * k)` low word (the `CompressKeyframes` conversions).
#[inline]
fn q(f: f32, k: f32) -> i16 {
    ftol32(x(f).fmul_m(k)) as i16
}

#[hook]
impl AnimBlendSequence {
    /// `CAnimBlendSequence::GetUKeyFrame(int32 n)` (0x4CF1F0): `m_Frames + n * (trans ? 0x20 : 0x14)`.
    #[hook(addr = 0x4CF1F0, conv = thiscall, name = "CAnimBlendSequence::GetUKeyFrame", expect = "8A 41 04 D0 E8", this = "CAnimBlendSequence")]
    pub fn get_u_key_frame(self, n: i32) -> GPtr<u8> {
        let stride = if flags(self) & FLAG_TRANS != 0 { 0x20 } else { 0x14 };
        frames(self).byte_add((n as isize).wrapping_mul(stride))
    }

    /// `CAnimBlendSequence::GetCKeyFrame(int32 n)` (0x4CF220): `m_Frames + n * (trans ? 0x10 : 0xA)`.
    #[hook(addr = 0x4CF220, conv = thiscall, name = "CAnimBlendSequence::GetCKeyFrame", expect = "8A 41 04 D0 E8", this = "CAnimBlendSequence")]
    pub fn get_c_key_frame(self, n: i32) -> GPtr<u8> {
        let stride = if flags(self) & FLAG_TRANS != 0 { 0x10 } else { 0xA };
        frames(self).byte_add((n as isize).wrapping_mul(stride))
    }

    /// `CAnimBlendSequence::CAnimBlendSequence()` (0x4D0C10): flags word, count, frames 0, tag word -1;
    /// returns `this`.
    #[hook(addr = 0x4D0C10, conv = thiscall, name = "CAnimBlendSequence::Constructor", expect = "8B C1 33 C9 66 89 48 04", this = "CAnimBlendSequence")]
    pub fn constructor(self) -> GPtr<u8> {
        self.flags_4().write(AnimBlendSequenceFlags::from_bits_retain(0));
        self.frames_num().write(0);
        self.frames().clear();
        self.bone_tag().write(0xFFFF);
        self.ptr()
    }

    /// `CAnimBlendSequence::~CAnimBlendSequence()` (0x4D0C30): frees the frames unless external.
    #[hook(addr = 0x4D0C30, conv = thiscall, name = "CAnimBlendSequence::Destructor", expect = "F6 41 04 08 75 0E", this = "CAnimBlendSequence")]
    pub fn destructor(self) {
        if flags(self) & FLAG_EXTERNAL == 0 {
            let f = frames(self);
            if !f.is_null() {
                mem_free(f);
            }
        }
    }

    /// `CAnimBlendSequence::SetName(const char*)` (0x4D0C50): hash = `CKeyGen::GetUppercaseKey(name)`;
    /// the flags are not touched (gta-reversed's bugfix clears bit 4; the original does not).
    #[hook(addr = 0x4D0C50, conv = thiscall, name = "CAnimBlendSequence::SetName", expect = "8B 44 24 04 56", this = "CAnimBlendSequence")]
    pub fn set_name(self, name: GPtr<u8>) {
        let h = get_uppercase_key(name);
        self.name_hash_key().write(h);
    }

    /// `CAnimBlendSequence::SetBoneTag(int32)` (0x4D0C70): for tag != -1 sets flag bit 4 and the low word.
    #[hook(addr = 0x4D0C70, conv = thiscall, name = "CAnimBlendSequence::SetBoneTag", expect = "8B 44 24 04 83 F8 FF", this = "CAnimBlendSequence")]
    pub fn set_bone_tag(self, tag: i32) {
        if tag != -1 {
            set_flags(self, flags(self) | FLAG_BONE_TAG);
            self.bone_tag().write(tag as u16);
        }
    }

    /// `CAnimBlendSequence::GetDataSize(bool compressed)` (0x4D0C90): frames * frame size.
    #[hook(addr = 0x4D0C90, conv = thiscall, name = "CAnimBlendSequence::GetDataSize", expect = "8A 44 24 04 84 C0", this = "CAnimBlendSequence")]
    pub fn get_data_size(self, compressed: u8) -> u32 {
        let n = i32::from(num_frames(self)) as u32;
        let trans = flags(self) & FLAG_TRANS != 0;
        n.wrapping_mul(match (compressed != 0, trans) {
            (true, true) => 16,
            (true, false) => 10,
            (false, true) => 32,
            (false, false) => 20,
        })
    }

    /// `CAnimBlendSequence::SetNumFrames(int32 count, bool hasTrans, bool compressed, void* data)`
    /// (0x4D0CD0): the flag bits are only OR-ed (bit 3 never written); null data = `CMemoryMgr::Malloc`.
    #[hook(addr = 0x4D0CD0, conv = thiscall, name = "CAnimBlendSequence::SetNumFrames", expect = "8A 44 24 08 53", this = "CAnimBlendSequence")]
    pub fn set_num_frames(self, count: i32, has_trans: u8, compressed: u8, data: GPtr<u8>) {
        let c = count as u32;
        let mut data = data;
        let size = if has_trans != 0 {
            set_flags(self, flags(self) | 3);
            if compressed != 0 { c << 4 } else { c << 5 }
        } else {
            set_flags(self, flags(self) | 1);
            if compressed != 0 { c.wrapping_mul(10) } else { c.wrapping_mul(20) }
        };
        if data.is_null() {
            data = mem_malloc(size, 0);
        }
        self.frames().write(data);
        self.frames_num().write(count as u16);
        if compressed != 0 {
            set_flags(self, flags(self) | FLAG_COMPRESSED);
        }
    }

    /// `CAnimBlendSequence::Uncompress(void* buffer)` (0x4D0D40): converts the compressed frames into
    /// `buffer` (or a new `CMemoryMgr::Malloc` block), frees the old frames unless external, then
    /// external = (buffer != null), compressed = 0.
    #[hook(addr = 0x4D0D40, conv = thiscall, name = "CAnimBlendSequence::Uncompress", expect = "56 8B F1 66 8B 46 06", this = "CAnimBlendSequence")]
    pub fn uncompress(self, buffer: GPtr<u8>) {
        let n = num_frames(self);
        if n == 0 {
            return;
        }
        let trans = flags(self) & FLAG_TRANS != 0;
        let dst = if !buffer.is_null() {
            buffer
        } else {
            let n = i32::from(n) as u32;
            mem_malloc(if trans { n << 5 } else { n.wrapping_mul(20) }, 0)
        };
        let src = frames(self);
        let mut i = 0i32;
        while i < i32::from(num_frames(self)) {
            if trans {
                let s = src.byte_add(i as isize * 0x10);
                let d = dst.byte_add(i as isize * 0x20);
                for k in 0..4 {
                    wr::<f32>(d, 4 * k, unq(rd::<i16>(s, 2 * k), K_INV4096));
                }
                wr::<f32>(d, 0x10, unq(rd::<i16>(s, 8), k_inv60()));
                for k in 0..3 {
                    wr::<f32>(d, 0x14 + 4 * k, unq(rd::<i16>(s, 0xA + 2 * k), K_INV1024));
                }
            } else {
                let s = src.byte_add(i as isize * 0xA);
                let d = dst.byte_add(i as isize * 0x14);
                for k in 0..4 {
                    wr::<f32>(d, 4 * k, unq(rd::<i16>(s, 2 * k), K_INV4096));
                }
                wr::<f32>(d, 0x10, unq(rd::<i16>(s, 8), k_inv60()));
            }
            i += 1;
        }
        if flags(self) & FLAG_EXTERNAL == 0 {
            mem_free(frames(self));
        }
        self.frames().write(dst);
        if !buffer.is_null() {
            set_flags(self, (flags(self) | FLAG_EXTERNAL) & !FLAG_COMPRESSED);
        } else {
            set_flags(self, flags(self) & !FLAG_EXTERNAL & !FLAG_COMPRESSED);
        }
    }

    /// `CAnimBlendSequence::CompressKeyframes(void* buffer)` (0x4D0F40): the reverse conversion
    /// (`_ftol(v * 4096)`, `_ftol(t * 60 + 0.5)`, `_ftol(p * 1024)`, low words); then external =
    /// (buffer != null), compressed = 1.
    #[hook(addr = 0x4D0F40, conv = thiscall, name = "CAnimBlendSequence::CompressKeyframes", expect = "51 53 8B D9 66 8B 43 06", this = "CAnimBlendSequence")]
    pub fn compress_keyframes(self, buffer: GPtr<u8>) {
        let n = num_frames(self);
        if n == 0 {
            return;
        }
        let trans = flags(self) & FLAG_TRANS != 0;
        let dst = if !buffer.is_null() {
            buffer
        } else {
            let n = i32::from(n) as u32;
            mem_malloc(if trans { n << 4 } else { n.wrapping_mul(10) }, 0)
        };
        let src = frames(self);
        let time = |f: f32| ftol32(x(f).fmul_m(60.0).fadd_m(0.5)) as i16;
        let mut i = 0i32;
        while i < i32::from(num_frames(self)) {
            if trans {
                let s = src.byte_add(i as isize * 0x20);
                let d = dst.byte_add(i as isize * 0x10);
                for k in 0..4 {
                    wr::<i16>(d, 2 * k, q(rd::<f32>(s, 4 * k), 4096.0));
                }
                wr::<i16>(d, 8, time(rd::<f32>(s, 0x10)));
                for k in 0..3 {
                    wr::<i16>(d, 0xA + 2 * k, q(rd::<f32>(s, 0x14 + 4 * k), 1024.0));
                }
            } else {
                let s = src.byte_add(i as isize * 0x14);
                let d = dst.byte_add(i as isize * 0xA);
                for k in 0..4 {
                    wr::<i16>(d, 2 * k, q(rd::<f32>(s, 4 * k), 4096.0));
                }
                wr::<i16>(d, 8, time(rd::<f32>(s, 0x10)));
            }
            i += 1;
        }
        if flags(self) & FLAG_EXTERNAL == 0 {
            mem_free(frames(self));
        }
        self.frames().write(dst);
        if !buffer.is_null() {
            set_flags(self, flags(self) | FLAG_EXTERNAL | FLAG_COMPRESSED);
        } else {
            set_flags(self, (flags(self) & !FLAG_EXTERNAL) | FLAG_COMPRESSED);
        }
    }

    /// `CAnimBlendSequence::MoveMemory()` (0x4D1150): own frames moved by `CMemoryMgr::MoveMemory`;
    /// AL = moved.
    #[hook(addr = 0x4D1150, conv = thiscall, name = "CAnimBlendSequence::MoveMemory", expect = "56 8B F1 8A 46 04", this = "CAnimBlendSequence")]
    pub fn move_memory(self) -> u8 {
        if flags(self) & FLAG_EXTERNAL != 0 {
            return 0;
        }
        let f = frames(self);
        if f.is_null() {
            return 0;
        }
        let n = mem_move_memory(f);
        if n.addr() == frames(self).addr() {
            return 0;
        }
        self.frames().write(n);
        1
    }
}

/// `CAnimBlendSequence::Print()` (0x4D1180): `ret` (not hookable).
#[sa_core::native(addr = 0x4D1180, conv = thiscall, name = "CAnimBlendSequence::Print")]
pub fn print(_this: GPtr<u8>) {}

#[hook]
impl AnimBlendSequence {
    /// `CAnimBlendSequence::RemoveQuaternionFlips()` (0x4D1190): for frames 1.., when the 4D dot product
    /// with the previous (already corrected) frame, `((pw*cw + pz*cz) + py*cy) + cx*px`, is < 0 the
    /// quaternion is negated.
    #[hook(addr = 0x4D1190, conv = thiscall, name = "CAnimBlendSequence::RemoveQuaternionFlips", expect = "66 8B 51 06 83 EC 20", this = "CAnimBlendSequence")]
    pub fn remove_quaternion_flips(self) {
        if num_frames(self) < 2 {
            return;
        }
        let mut prev = [0u32; 4];
        let f0 = frames(self);
        for (k, p) in prev.iter_mut().enumerate() {
            *p = rd::<u32>(f0, 4 * k as isize);
        }
        let mut i = 1i32;
        while i < i32::from(num_frames(self)) {
            let stride = if flags(self) & FLAG_TRANS != 0 { 0x20 } else { 0x14 };
            let c = frames(self).byte_add(i as isize * stride);
            let cv = |k: isize| x(rd::<f32>(c, 4 * k));
            let pv = |k: usize| x(f32::from_bits(prev[k]));
            let s = pv(3)
                .fmul(cv(3))
                .fadd(pv(2).fmul(cv(2)))
                .fadd(pv(1).fmul(cv(1)))
                .fadd(cv(0).fmul(pv(0)));
            if s.fcom(X87::zero()) == sa_math::x87::Cmp::Less {
                for k in 0..4 {
                    let p = at::<f32>(c, 4 * k);
                    p.write(x(p.read()).fchs().to_f32());
                }
            }
            for (k, p) in prev.iter_mut().enumerate() {
                *p = rd::<u32>(c, 4 * k as isize);
            }
            i += 1;
        }
    }

    /// `CAnimBlendSequence::RemoveUncompressedData(void* buffer)` (0x4D12A0): with frames,
    /// `CompressKeyframes(buffer)` (tail jump).
    #[hook(addr = 0x4D12A0, conv = thiscall, name = "CAnimBlendSequence::RemoveUncompressedData", expect = "66 83 79 06 00", this = "CAnimBlendSequence")]
    pub fn remove_uncompressed_data(self, buffer: GPtr<u8>) {
        if num_frames(self) != 0 {
            call_compress_keyframes(self.ptr(), buffer);
        }
    }
}

orig! {
    /// `CAnimBlendSequence::CompressKeyframes` (0x4D0F40)
    pub fn call_compress_keyframes(this: GPtr<u8>, buffer: GPtr<u8>) = thiscall 0x4D0F40 => AnimBlendSequence::compress_keyframes_port;
    /// `CAnimBlendSequence::Uncompress` (0x4D0D40)
    pub fn call_uncompress(this: GPtr<u8>, buffer: GPtr<u8>) = thiscall 0x4D0D40 => AnimBlendSequence::uncompress_port;
    /// `CAnimBlendSequence::MoveMemory` (0x4D1150)
    pub fn call_move_memory(this: GPtr<u8>) -> u8 = thiscall 0x4D1150 => AnimBlendSequence::move_memory_port;
    /// `CAnimBlendSequence::RemoveQuaternionFlips` (0x4D1190)
    pub fn call_remove_quaternion_flips(this: GPtr<u8>) = thiscall 0x4D1190 => AnimBlendSequence::remove_quaternion_flips_port;
    /// `CAnimBlendSequence::~CAnimBlendSequence` (0x4D0C30)
    pub fn call_destructor(this: GPtr<u8>) = thiscall 0x4D0C30 => AnimBlendSequence::destructor_port;
    /// `CAnimBlendSequence::GetDataSize` (0x4D0C90)
    pub fn call_get_data_size(this: GPtr<u8>, compressed: u8) -> u32 = thiscall 0x4D0C90 => AnimBlendSequence::get_data_size_port;
}

pub const HOOKS: &[HookReg] = &[
    HOOK_ANIM_BLEND_SEQUENCE_GET_U_KEY_FRAME,
    HOOK_ANIM_BLEND_SEQUENCE_GET_C_KEY_FRAME,
    HOOK_ANIM_BLEND_SEQUENCE_CONSTRUCTOR,
    HOOK_ANIM_BLEND_SEQUENCE_DESTRUCTOR,
    HOOK_ANIM_BLEND_SEQUENCE_SET_NAME,
    HOOK_ANIM_BLEND_SEQUENCE_SET_BONE_TAG,
    HOOK_ANIM_BLEND_SEQUENCE_GET_DATA_SIZE,
    HOOK_ANIM_BLEND_SEQUENCE_SET_NUM_FRAMES,
    HOOK_ANIM_BLEND_SEQUENCE_UNCOMPRESS,
    HOOK_ANIM_BLEND_SEQUENCE_COMPRESS_KEYFRAMES,
    HOOK_ANIM_BLEND_SEQUENCE_MOVE_MEMORY,
    HOOK_ANIM_BLEND_SEQUENCE_REMOVE_QUATERNION_FLIPS,
    HOOK_ANIM_BLEND_SEQUENCE_REMOVE_UNCOMPRESSED_DATA,
];
