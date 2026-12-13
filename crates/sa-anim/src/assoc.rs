//! ANIM: `CAnimBlendAssociation` and `CAnimBlendStaticAssociation` (PORT-ANIM-INPUT). Ported from the
//! 1.0 US bytes (gta-reversed `AnimBlendAssociation.cpp`, `AnimBlendStaticAssociation.cpp` as reading
//! aids, `docs/re/specs/ANIM/CAnimBlend*Association*.md`). See `docs/arch/anim-input-port.md`.
//!
//! `CAnimBlendAssociation` (0x3C): +0x0 vtable (0x85C6D0), +0x4/+0x8 `m_Link` (next/prev), +0xC
//! `m_NumBlendNodes` (int16), +0xE `m_AnimGroupId`, +0x10 `m_BlendNodes` (`CAnimBlendNode[]`, 0x18
//! each, 64-byte aligned block), +0x14 `m_BlendHier`, +0x18 `m_BlendAmount`, +0x1C `m_BlendDelta`,
//! +0x20 `m_CurrentTime`, +0x24 `m_Speed`, +0x28 `m_TimeStep`, +0x2C `m_AnimId`, +0x2E `m_Flags`
//! (u16), +0x30 `m_nCallbackType`, +0x34 `m_pCallbackFunc`, +0x38 `m_pCallbackData`.
//! `CAnimBlendStaticAssociation` (0x14): +0x0 vtable (0x85C6CC), +0x4 `m_NumBlendNodes` (int16), +0x6
//! `m_AnimId`, +0x8 `m_AnimGroupId`, +0xA `m_Flags`, +0xC `m_BlendSeqs` (`CAnimBlendSequence*[]`),
//! +0x10 `m_BlendHier`.

use crate::views::AnimBlendNode;
use crate::views::AnimBlendSequence;
use sa_core::view::View;
use crate::views::AnimFlags;
use crate::views::AnimBlendStaticAssociation;
use crate::views::AnimBlendHierarchy;
use crate::views::AnimBlendClumpData;
use crate::views::AnimBlendAssociation;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::orig;

use crate::common::{g, rd, wr, x};
use crate::sequence::{self, FLAG_BONE_TAG, crt_free, mem_free, mem_malloc};

sa_core::globals! {
    list GLOBALS;
}

/// `CAnimBlendAssociation` vtable.
pub const VTBL_ASSOC: u32 = 0x85C6D0;
/// `CAnimBlendStaticAssociation` vtable.
pub const VTBL_STATIC: u32 = 0x85C6CC;
/// `ClumpOffset` (RpAnimBlend plugin offset of `CAnimBlendClumpData*` in an `RpClump`).
pub const CLUMP_OFFSET: usize = 0xB5F878;

pub use sa_core::bindings::mem_free_align;
pub use sa_core::bindings::mem_malloc_align;
pub use crate::bindings::anim_blend_node_find_key_frame as node_find_key_frame;
pub use crate::bindings::anim_add_block_ref as add_anim_block_ref;
pub use crate::bindings::assoc_set_current_time as call_set_current_time;
pub use crate::bindings::uncompress_animation;
orig! {
    /// `CAnimBlendNode::Init()` (0x4CFB70)
    pub fn node_init(this: GPtr<u8>) = thiscall 0x4CFB70 => crate::views::AnimBlendNode::init_port;
    /// `CAnimBlendNode::SetupKeyFrameCompressed()` (0x4D0650)
    pub fn node_setup_key_frame_compressed(this: GPtr<u8>) -> u8 = thiscall 0x4D0650 => crate::views::AnimBlendNode::setup_key_frame_compressed_port;
    /// `RpAnimBlendClumpFindBone(RpClump*, uint32 boneTag)` (0x4D6400)
    pub fn clump_find_bone(clump: GPtr<u8>, tag: i32) -> GPtr<u8> = cdecl 0x4D6400 => unported;
    /// `RpAnimBlendClumpFindFrameFromHashKey(RpClump*, uint32 key)` (0x4D6370)
    pub fn clump_find_frame_from_hash_key(clump: GPtr<u8>, key: u32) -> GPtr<u8> = cdecl 0x4D6370 => unported;
    /// `CAnimBlendAssociation::AllocateAnimBlendNodeArray(int32)` (0x4CE9F0)
    pub fn call_allocate_anim_blend_node_array(this: GPtr<u8>, n: i32) = thiscall 0x4CE9F0 => AnimBlendAssociation::allocate_anim_blend_node_array_port;
    /// `CAnimBlendAssociation::Init(RpClump*, CAnimBlendHierarchy*)` (0x4CED50)
    pub fn call_init_clump(this: GPtr<u8>, clump: GPtr<u8>, h: GPtr<u8>) = thiscall 0x4CED50 => AnimBlendAssociation::init_clump_port;
    /// `CAnimBlendAssociation::Init(CAnimBlendAssociation&)` (0x4CEE40)
    pub fn call_init_assoc(this: GPtr<u8>, src: GPtr<u8>) = thiscall 0x4CEE40 => AnimBlendAssociation::init_assoc_port;
    /// `CAnimBlendAssociation::Init(CAnimBlendStaticAssociation&)` (0x4CEEC0)
    pub fn call_init_static(this: GPtr<u8>, src: GPtr<u8>) = thiscall 0x4CEEC0 => AnimBlendAssociation::init_static_port;
    /// `CAnimBlendStaticAssociation::AllocateSequenceArray(int32)` (0x4CE960)
    pub fn call_allocate_sequence_array(this: GPtr<u8>, n: i32) = thiscall 0x4CE960 => AnimBlendStaticAssociation::allocate_sequence_array_port;
    /// `CAnimBlendStaticAssociation::Init(RpClump*, CAnimBlendHierarchy*)` (0x4CEC20)
    pub fn call_static_init(this: GPtr<u8>, clump: GPtr<u8>, h: GPtr<u8>) = thiscall 0x4CEC20 => AnimBlendStaticAssociation::static_init_port;
    /// `CAnimBlendStaticAssociation::~CAnimBlendStaticAssociation()` (0x4CEC00)
    pub fn call_static_dtor(this: GPtr<u8>) = thiscall 0x4CEC00 => AnimBlendStaticAssociation::static_dtor_port;
}

#[inline]
fn flags(a: AnimBlendAssociation) -> u16 {
    a.flags().read().bits()
}
#[inline]
fn hier(a: AnimBlendAssociation) -> AnimBlendHierarchy {
    a.hierarchy().get()
}
#[inline]
fn num_nodes(a: AnimBlendAssociation) -> i16 {
    a.num_blend_nodes().read() as i16
}

#[hook]
impl AnimBlendAssociation {
    /// `CAnimBlendAssociation::CAnimBlendAssociation()` (0x4CE9B0): every field but the node count and
    /// the callback pointers (gta-reversed also nulls those); returns `this`.
    #[hook(addr = 0x4CE9B0, conv = thiscall, name = "CAnimBlendAssociation::Constructor0-", expect = "8B C1 33 C9 BA 00 00 80 3F", this = "CAnimBlendAssociation")]
    pub fn constructor0(self) -> GPtr<u8> {
        self.vtable().write(VTBL_ASSOC);
        self.anim_group_id().write(u16::MAX);
        self.blend_nodes().clear();
        self.hierarchy().clear();
        self.blend_amount().write(1.0);
        self.blend_delta().write(0.0);
        self.current_time().write(0.0);
        self.speed().write(1.0);
        self.time_step().write(0.0);
        self.anim_id().write(-1);
        self.flags().write(AnimFlags::from_bits_retain(0));
        self.callback_type().write(0);
        self.link().next().clear();
        self.link().prev().clear();
        self.ptr()
    }
}

/// The common field setup of the three non-default constructors (everything but the anim id, group
/// id and flags, which `Init` sets).
fn construct_common(this: GPtr<u8>) {
    let anim_blend_association = AnimBlendAssociation::from(this);
    anim_blend_association.blend_nodes().clear();
    anim_blend_association.blend_amount().write(1.0);
    anim_blend_association.blend_delta().write(0.0);
    anim_blend_association.current_time().write(0.0);
    anim_blend_association.speed().write(1.0);
    anim_blend_association.time_step().write(0.0);
    anim_blend_association.callback_type().write(0);
    anim_blend_association.vtable().write(VTBL_ASSOC);
    anim_blend_association.link().next().clear();
    anim_blend_association.link().prev().clear();
}

/// `ReferenceAnimBlock` as the constructors inline it.
fn reference_block(this: GPtr<u8>) {
    let anim_blend_association = AnimBlendAssociation::from(this);
    if flags(AnimBlendAssociation::from(this)) & 0x4000 == 0 {
        add_anim_block_ref(hier(AnimBlendAssociation::from(this)).anim_block().read() as i32);
        anim_blend_association.flags().byte_insert(AnimFlags::REFERENCE_BLOCK);
    }
}

#[hook]
impl AnimBlendAssociation {
    /// `CAnimBlendAssociation::AllocateAnimBlendNodeArray(int32 n)` (0x4CE9F0): a
    /// `CMemoryMgr::MallocAlign(((n*0x18 - 1) >> 6) + 1) << 6, 0x40, 0)` block, every node `Init`.
    #[hook(addr = 0x4CE9F0, conv = thiscall, name = "CAnimBlendAssociation::AllocateAnimBlendNodeArray", expect = "53 57 8B 7C 24 0C", this = "CAnimBlendAssociation")]
    pub fn allocate_anim_blend_node_array(self, n: i32) {
        let size = (((n.wrapping_mul(0x18) as u32).wrapping_sub(1) >> 6) + 1) << 6;
        let p = mem_malloc_align(size, 0x40, 0);
        self.blend_nodes().write(p.into());
        let mut i = 0;
        while i < n {
            node_init(self.blend_nodes().get().ptr().byte_add(i as isize * 0x18));
            i += 1;
        }
    }

    /// `CAnimBlendAssociation::FreeAnimBlendNodeArray()` (0x4CEA40): `CMemoryMgr::FreeAlign(nodes)`.
    #[hook(addr = 0x4CEA40, conv = thiscall, name = "CAnimBlendAssociation::FreeAnimBlendNodeArray", expect = "8B 41 10 85 C0", this = "CAnimBlendAssociation")]
    pub fn free_anim_blend_node_array(self) {
        let p = self.blend_nodes().get().ptr();
        if !p.is_null() {
            mem_free_align(p);
        }
    }

    /// `CAnimBlendAssociation::ReferenceAnimBlock()` (0x4CEA50): once (flag 0x4000), `AddAnimBlockRef` of
    /// the hierarchy's block.
    #[hook(addr = 0x4CEA50, conv = thiscall, name = "CAnimBlendAssociation::ReferenceAnimBlock", expect = "56 33 C0 8B F1", this = "CAnimBlendAssociation")]
    pub fn reference_anim_block(self) {
        reference_block(self.ptr());
    }

    /// `CAnimBlendAssociation::SetCurrentTime(float t)` (0x4CEA80): at or past the end a looped animation
    /// wraps by repeated subtraction (never returns for a 0 total time with t >= 0, as the original),
    /// else it is clamped to the total; then `UncompressAnimation` and every node with a sequence is
    /// re-seeked (`SetupKeyFrameCompressed` when kept compressed, else `FindKeyFrame(time)`).
    #[hook(addr = 0x4CEA80, conv = thiscall, name = "CAnimBlendAssociation::SetCurrentTime", expect = "8B 44 24 04 D9 44 24 04", this = "CAnimBlendAssociation")]
    pub fn set_current_time(self, t: f32) {
        let h = hier(self);
        self.current_time().write(t);
        if !x(t).fcom(x(h.total_time().read())).c0() {
            if flags(self) & 2 != 0 {
                loop {
                    let c = x(self.current_time().read()).fsub_m(h.total_time().read()).to_f32();
                    self.current_time().write(c);
                    let tot = x(hier(self).total_time().read());
                    if tot.fcom(x(c)).test_parity(0x41) {
                        break;
                    }
                }
            } else {
                self.current_time().write(f32::from_bits(h.total_time().read().to_bits()));
            }
        }
        uncompress_animation(h.ptr());
        let keep = hier(self).keep_compressed().read_raw() != 0;
        let mut i = 0;
        while i < i32::from(num_nodes(self)) {
            let node = AnimBlendNode::from(self.blend_nodes().get().ptr().byte_add(i as isize * 0x18));
            if node.seq().read().is_some() {
                if keep {
                    node_setup_key_frame_compressed(node.ptr());
                } else {
                    node_find_key_frame(node.ptr(), self.current_time().read());
                }
            }
            i += 1;
        }
    }

    /// `CAnimBlendAssociation::SyncAnimation(CAnimBlendAssociation* other)` (0x4CEB40):
    /// `SetCurrentTime(other->time / other->total * total)`.
    #[hook(addr = 0x4CEB40, conv = thiscall, name = "CAnimBlendAssociation::SyncAnimation", expect = "8B 44 24 04 D9 40 20", this = "CAnimBlendAssociation")]
    pub fn sync_animation(self, other: AnimBlendAssociation) {
        let t = x(other.current_time().read())
            .fdiv_m(hier(other).total_time().read())
            .fmul_m(hier(self).total_time().read())
            .to_f32();
        call_set_current_time(self.ptr(), t);
    }

    /// `CAnimBlendAssociation::GetNode(int32 i)` (0x4CEB60): `m_BlendNodes + i * 0x18`.
    #[hook(addr = 0x4CEB60, conv = thiscall, name = "CAnimBlendAssociation::GetNode", expect = "8B 44 24 04 8B 49 10", this = "CAnimBlendAssociation")]
    pub fn get_node(self, i: i32) -> GPtr<u8> {
        self.blend_nodes().get().ptr().byte_add((i as isize).wrapping_mul(0x18))
    }

    /// `CAnimBlendAssociation::Start(float t)` (0x4CEB70): PLAYING, then `SetCurrentTime(t)` (tail jump).
    #[hook(addr = 0x4CEB70, conv = thiscall, name = "CAnimBlendAssociation::Start", expect = "80 49 2E 01 E9 07 FF FF FF", this = "CAnimBlendAssociation")]
    pub fn start(self, t: f32) {
        self.flags().byte_insert(AnimFlags::IS_PLAYING);
        call_set_current_time(self.ptr(), t);
    }

    /// `CAnimBlendAssociation::SetBlendTo(float target, float delta)` (0x4CEB80):
    /// `m_BlendDelta = (target - m_BlendAmount) * delta`.
    #[hook(addr = 0x4CEB80, conv = thiscall, name = "CAnimBlendAssociation::SetBlendTo", expect = "D9 44 24 04 D8 61 18", this = "CAnimBlendAssociation")]
    pub fn set_blend_to(self, target: f32, delta: f32) {
        self.blend_delta().write(x(target).fsub_m(self.blend_amount().read()).fmul_m(delta).to_f32());
    }

    /// `CAnimBlendAssociation::SetBlend(float amount, float delta)` (0x4CEBA0): raw stores.
    #[hook(addr = 0x4CEBA0, conv = thiscall, name = "CAnimBlendAssociation::SetBlend", expect = "8B 44 24 04 8B 54 24 08", this = "CAnimBlendAssociation")]
    pub fn set_blend(self, amount: u32, delta: u32) {
        self.blend_amount().write(f32::from_bits(amount));
        self.blend_delta().write(f32::from_bits(delta));
    }

    /// `CAnimBlendAssociation::SetDeleteCallback(fn, data)` (0x4CEBC0): type 2.
    #[hook(addr = 0x4CEBC0, conv = thiscall, name = "CAnimBlendAssociation::SetDeleteCallback", expect = "8B 44 24 04 8B 54 24 08", this = "CAnimBlendAssociation")]
    pub fn set_delete_callback(self, f: u32, data: u32) {
        self.callback_type().write(2);
        self.callback_func().ptr().cast::<u32>().write(f);
        self.callback_data().ptr().cast::<u32>().write(data);
    }

    /// `CAnimBlendAssociation::SetFinishCallback(fn, data)` (0x4CEBE0): type 1.
    #[hook(addr = 0x4CEBE0, conv = thiscall, name = "CAnimBlendAssociation::SetFinishCallback", expect = "8B 44 24 04 8B 54 24 08", this = "CAnimBlendAssociation")]
    pub fn set_finish_callback(self, f: u32, data: u32) {
        self.callback_type().write(1);
        self.callback_func().ptr().cast::<u32>().write(f);
        self.callback_data().ptr().cast::<u32>().write(data);
    }
}

/// The frame of a sequence in a clump (by bone tag when the sequence has one, else by name hash).
fn find_frame(clump: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    if sequence::flags(AnimBlendSequence::from(s)) & FLAG_BONE_TAG != 0 {
        clump_find_bone(clump, i32::from(rd::<i16>(s, 0)))
    } else {
        clump_find_frame_from_hash_key(clump, rd::<u32>(s, 0))
    }
}

/// `(frame - clumpData->frames) / sizeof(AnimBlendFrameData)` (MSVC signed division by 0x18).
fn frame_index(frame: GPtr<u8>, cd: AnimBlendClumpData) -> i32 {
    (frame.addr() as u32).wrapping_sub(cd.frame_datas().ptr().cast::<u32>().read()) as i32 / 0x18
}

#[hook]
impl AnimBlendAssociation {
    /// `CAnimBlendAssociation::Init(RpClump*, CAnimBlendHierarchy*)` (0x4CED50): one node per clump frame
    /// (each pointing back here), every sequence with frames attached to the node of its clump frame.
    #[hook(addr = 0x4CED50, conv = thiscall, name = "CAnimBlendAssociation::Init-0", expect = "51 A1 78 F8 B5 00", this = "CAnimBlendAssociation")]
    pub fn init_clump(self, clump: GPtr<u8>, h: AnimBlendHierarchy) {
        let cd = AnimBlendClumpData::from(rd::<GPtr<u8>>(clump, g::<i32>(CLUMP_OFFSET).read() as isize));
        let nf = cd.num_frame_data().read();
        self.num_blend_nodes().write(nf as u16);
        call_allocate_anim_blend_node_array(self.ptr(), i32::from(nf as u16 as i16));
        let mut i = 0;
        while i < i32::from(num_nodes(self)) {
            wr::<GPtr<u8>>(self.blend_nodes().get().ptr(), i as isize * 0x18 + 0x14, self.ptr());
            i += 1;
        }
        self.hierarchy().write(h.into());
        let mut j = 0;
        while j < i32::from(h.seq_count().read() as i16) {
            let s = h.sequences().get().ptr().byte_add(j as isize * 0xC);
            let f = find_frame(clump, s);
            if !f.is_null() && sequence::num_frames(AnimBlendSequence::from(s)) > 0 {
                let k = frame_index(f, cd);
                wr::<GPtr<u8>>(self.blend_nodes().get().ptr(), k as isize * 0x18 + 0x10, s);
            }
            j += 1;
        }
    }

    /// `CAnimBlendAssociation::Init(CAnimBlendAssociation& src)` (0x4CEE40): copies the hierarchy, node
    /// count, flags, anim and group ids, then a new node array with the source's nodes copied (0x18 bytes
    /// each) and re-pointed here.
    #[hook(addr = 0x4CEE40, conv = thiscall, name = "CAnimBlendAssociation::Init-1", expect = "53 8B D9 55 8B 6C 24 0C", this = "CAnimBlendAssociation")]
    pub fn init_assoc(self, src: AnimBlendAssociation) {
        self.hierarchy().ptr().cast::<u32>().write(src.hierarchy().ptr().cast::<u32>().read());
        self.num_blend_nodes().write(src.num_blend_nodes().read());
        self.flags().write(AnimFlags::from_bits_retain(src.flags().read().bits()));
        self.anim_id().write((src.anim_id().read() as u16) as i16);
        self.anim_group_id().write(src.anim_group_id().read());
        call_allocate_anim_blend_node_array(self.ptr(), i32::from(num_nodes(self)));
        let mut i = 0;
        while i < i32::from(num_nodes(self)) {
            let off = i as isize * 0x18;
            let s = src.blend_nodes().get().ptr().byte_add(off);
            let d = self.blend_nodes().get().ptr().byte_add(off);
            for k in 0..6 {
                wr::<u32>(d, 4 * k, rd::<u32>(s, 4 * k));
            }
            wr::<GPtr<u8>>(self.blend_nodes().get().ptr(), off + 0x14, self.ptr());
            i += 1;
        }
    }

    /// `CAnimBlendAssociation::Init(CAnimBlendStaticAssociation& src)` (0x4CEEC0): hierarchy, counts,
    /// ids and flags from the static association; one node per sequence slot, pointing back here.
    #[hook(addr = 0x4CEEC0, conv = thiscall, name = "CAnimBlendAssociation::Init-2", expect = "56 8B F1 57 8B 7C 24 0C", this = "CAnimBlendAssociation")]
    pub fn init_static(self, src: AnimBlendAssociation) {
        self.hierarchy().ptr().cast::<u32>().write(src.blend_nodes().ptr().cast::<u32>().read());
        self.num_blend_nodes().write(rd::<u16>(src.ptr(), 4));
        self.flags().write(AnimFlags::from_bits_retain(rd::<u16>(src.ptr(), 0xA)));
        self.anim_id().write((rd::<u16>(src.ptr(), 6)) as i16);
        self.anim_group_id().write(rd::<u16>(src.ptr(), 8));
        call_allocate_anim_blend_node_array(self.ptr(), i32::from(num_nodes(self)));
        let mut i = 0;
        while i < i32::from(num_nodes(self)) {
            let s = rd::<u32>(rd::<GPtr<u8>>(src.ptr(), 0xC), i as isize * 4);
            let off = i as isize * 0x18;
            wr::<u32>(self.blend_nodes().get().ptr(), off + 0x10, s);
            wr::<GPtr<u8>>(self.blend_nodes().get().ptr(), off + 0x14, self.ptr());
            i += 1;
        }
    }

    /// `CAnimBlendAssociation::CAnimBlendAssociation(RpClump*, CAnimBlendHierarchy*)` (0x4CEFC0): field
    /// defaults, `Init(clump, hier)`; returns `this` (no block reference here).
    #[hook(addr = 0x4CEFC0, conv = thiscall, name = "CAnimBlendAssociation::Constructor1-clump_hier", expect = "33 C0 56 8B F1", this = "CAnimBlendAssociation")]
    pub fn constructor1(self, clump: GPtr<u8>, h: AnimBlendHierarchy) -> GPtr<u8> {
        self.blend_amount().write(1.0);
        self.speed().write(1.0);
        self.blend_nodes().write(None);
        self.blend_delta().write(0.0);
        self.current_time().write(0.0);
        self.time_step().write(0.0);
        self.flags().write(AnimFlags::from_bits_retain(0));
        self.callback_type().write(0);
        self.vtable().write(VTBL_ASSOC);
        self.anim_group_id().write(u16::MAX);
        self.anim_id().write(-1);
        self.link().next().write(None);
        self.link().prev().write(None);
        call_init_clump(self.ptr(), clump, h.ptr());
        self.ptr()
    }

    /// `CAnimBlendAssociation::CAnimBlendAssociation(CAnimBlendAssociation&)` (0x4CF020): field defaults,
    /// `Init(src)`, `ReferenceAnimBlock` (inlined); returns `this`.
    #[hook(addr = 0x4CF020, conv = thiscall, name = "CAnimBlendAssociation::Constructor2-blend", expect = "33 C0 56 8B F1", this = "CAnimBlendAssociation")]
    pub fn constructor2(self, src: AnimBlendAssociation) -> GPtr<u8> {
        construct_common(self.ptr());
        call_init_assoc(self.ptr(), src.ptr());
        reference_block(self.ptr());
        self.ptr()
    }

    /// `CAnimBlendAssociation::CAnimBlendAssociation(CAnimBlendStaticAssociation&)` (0x4CF080): as the
    /// copy constructor from a static association.
    #[hook(addr = 0x4CF080, conv = thiscall, name = "CAnimBlendAssociation::Constructor3-static_blend", expect = "33 C0 56 8B F1", this = "CAnimBlendAssociation")]
    pub fn constructor3(self, src: AnimBlendAssociation) -> GPtr<u8> {
        construct_common(self.ptr());
        call_init_static(self.ptr(), src.ptr());
        reference_block(self.ptr());
        self.ptr()
    }
}

// ---- CAnimBlendStaticAssociation ---------------------------------------------------------------------

#[hook]
impl AnimBlendStaticAssociation {
    /// `CAnimBlendStaticAssociation::CAnimBlendStaticAssociation()` (0x4CE940): ids -1, flags/sequences/
    /// hierarchy 0 (the node count is not written); returns `this`.
    #[hook(addr = 0x4CE940, conv = thiscall, name = "CAnimBlendStaticAssociation::Constructor1", expect = "8B C1 83 C9 FF", this = "CAnimBlendStaticAssociation")]
    pub fn static_constructor1(self) -> GPtr<u8> {
        self.anim_id().write(u16::MAX);
        self.anim_group_id().write(u16::MAX);
        self.vtable().write(VTBL_STATIC);
        self.flags().write(0);
        self.blend_seqs().clear();
        self.blend_hier().clear();
        self.ptr()
    }

    /// `CAnimBlendStaticAssociation::AllocateSequenceArray(int32 n)` (0x4CE960): `CMemoryMgr::Malloc(n*4)`,
    /// zeroed.
    #[hook(addr = 0x4CE960, conv = thiscall, name = "CAnimBlendStaticAssociation::AllocateSequenceArray", expect = "56 57 8B 7C 24 0C", this = "CAnimBlendStaticAssociation")]
    pub fn allocate_sequence_array(self, n: i32) {
        let p = mem_malloc((n as u32).wrapping_mul(4), 0);
        self.blend_seqs().write(p);
        let mut i = 0;
        while i < n {
            wr::<u32>(self.blend_seqs().read(), i as isize * 4, 0);
            i += 1;
        }
    }

    /// `CAnimBlendStaticAssociation::FreeSequenceArray()` (0x4CE9A0): `CMemoryMgr::Free` (field kept).
    #[hook(addr = 0x4CE9A0, conv = thiscall, name = "CAnimBlendStaticAssociation::FreeSequenceArray", expect = "8B 41 0C 85 C0", this = "CAnimBlendStaticAssociation")]
    pub fn free_sequence_array(self) {
        let p = self.blend_seqs().read();
        if !p.is_null() {
            mem_free(p);
        }
    }

    /// `CAnimBlendStaticAssociation::~CAnimBlendStaticAssociation()` (0x4CEC00): vtable, sequence array
    /// freed (field kept).
    #[hook(addr = 0x4CEC00, conv = thiscall, name = "CAnimBlendStaticAssociation::~CAnimBlendStaticAssociation", expect = "C7 01 CC C6 85 00", this = "CAnimBlendStaticAssociation")]
    pub fn static_dtor(self) {
        self.vtable().write(VTBL_STATIC);
        let p = self.blend_seqs().read();
        if !p.is_null() {
            mem_free(p);
        }
    }

    /// `CAnimBlendStaticAssociation::Init(RpClump*, CAnimBlendHierarchy*)` (0x4CEC20): without a clump
    /// only the hierarchy; else one sequence slot per clump frame, each sequence with frames stored at
    /// the index of its clump frame.
    #[hook(addr = 0x4CEC20, conv = thiscall, name = "CAnimBlendStaticAssociation::Init", expect = "51 8B 44 24 08", this = "CAnimBlendStaticAssociation")]
    pub fn static_init(self, clump: GPtr<u8>, h: AnimBlendHierarchy) {
        if clump.is_null() {
            self.blend_hier().write(h.into());
            return;
        }
        let cd = AnimBlendClumpData::from(rd::<GPtr<u8>>(clump, g::<i32>(CLUMP_OFFSET).read() as isize));
        let nf = cd.num_frame_data().read();
        self.num_blend_nodes().write(nf as u16);
        call_allocate_sequence_array(self.ptr(), i32::from(nf as u16 as i16));
        self.blend_hier().write(h.into());
        let mut j = 0;
        while j < i32::from(h.seq_count().read() as i16) {
            let s = h.sequences().get().ptr().byte_add(j as isize * 0xC);
            let f = find_frame(clump, s);
            if !f.is_null() && sequence::num_frames(AnimBlendSequence::from(s)) > 0 {
                let k = frame_index(f, cd);
                wr::<GPtr<u8>>(self.blend_seqs().read(), k as isize * 4, s);
            }
            j += 1;
        }
    }

    /// `CAnimBlendStaticAssociation::CAnimBlendStaticAssociation(RpClump*, CAnimBlendHierarchy*)`
    /// (0x4CEF60): ids -1, flags/sequences 0, `Init(clump, hier)`; returns `this`.
    #[hook(addr = 0x4CEF60, conv = thiscall, name = "CAnimBlendStaticAssociation::Constructor2", expect = "56 8B F1 8B 4C 24 08", this = "CAnimBlendStaticAssociation")]
    pub fn static_constructor2(self, clump: GPtr<u8>, h: AnimBlendHierarchy) -> GPtr<u8> {
        self.anim_id().write(u16::MAX);
        self.anim_group_id().write(u16::MAX);
        self.flags().write(0);
        self.blend_seqs().write(GPtr::NULL);
        self.vtable().write(VTBL_STATIC);
        call_static_init(self.ptr(), clump, h.ptr());
        self.ptr()
    }

    /// `CAnimBlendStaticAssociation` scalar/vector deleting destructor (0x4CDF50, vtable slot 0):
    /// flags bit 1 = vector (`eh vector destructor iterator` over the count at [-4], then `free(this-4)`
    /// when bit 0), else the destructor and `free(this)` when bit 0. Returns the freed address.
    #[hook(addr = 0x4CDF50, conv = thiscall, name = "CAnimBlendStaticAssociation::Destructor", expect = "53 8A 5C 24 08", this = "CAnimBlendStaticAssociation")]
    pub fn static_deleting_dtor(self, fl: u8) -> GPtr<u8> {
        if fl & 2 != 0 {
            let n = rd::<u32>(self.ptr(), -4);
            crate::hierarchy::eh_vector_dtor(self.ptr(), 0x14, n, 0x4CEC00);
            let base = self.ptr().byte_add(-4);
            if fl & 1 != 0 {
                crt_free(base);
            }
            return base;
        }
        call_static_dtor(self.ptr());
        if fl & 1 != 0 {
            crt_free(self.ptr());
        }
        self.ptr()
    }
}

/// The default callback `CDefaultAnimCallback::DefaultAnimCB` (0x4D1390) the callbacks are reset to.
pub const DEFAULT_ANIM_CB: u32 = 0x4D1390;

pub use crate::bindings::anim_set_delete_callback as call_set_delete_callback;
pub use crate::bindings::assoc_set_finish_callback as call_set_finish_callback;
orig! {
    /// an association callback `void (*)(CAnimBlendAssociation*, void*)` (cdecl)
    pub fn call_assoc_callback(f: u32, a: GPtr<u8>, data: u32) = cdecl dyn => unported;
    /// the association's virtual deleting destructor (vtable slot 0)
    pub fn assoc_vdelete(this: GPtr<u8>, fl: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
}

#[hook]
impl AnimBlendAssociation {
    /// `CAnimBlendAssociation::UpdateTimeStep(float speedMult, float timeMult)` (0x4D13A0): while playing,
    /// `m_TimeStep = m_Speed * speedMult`, or (flag 0x20) `total * timeMult * speedMult`.
    #[hook(addr = 0x4D13A0, conv = thiscall, name = "CAnimBlendAssociation::UpdateTimeStep", expect = "8A 41 2E A8 01", this = "CAnimBlendAssociation")]
    pub fn update_time_step(self, speed_mult: f32, time_mult: f32) {
        let f = rd::<u8>(self.ptr(), 0x2E);
        if f & 1 == 0 {
            return;
        }
        let v = if f & 0x20 == 0 {
            x(self.speed().read()).fmul_m(speed_mult)
        } else {
            x(hier(self).total_time().read()).fmul_m(time_mult).fmul_m(speed_mult)
        };
        self.time_step().write(v.to_f32());
    }

    /// `CAnimBlendAssociation::UpdateTime(float, float)` (0x4D13D0): advances the current time by the time
    /// step while playing; at the end: looped = wrap once, else clamp, fade out (flag 8: flag 4, delta
    /// -4), and a finish callback is called once (then reset to the default callback). AL = 1 always.
    #[hook(addr = 0x4D13D0, conv = thiscall, name = "CAnimBlendAssociation::UpdateTime", expect = "51 56 8B F1 F6 46 2E 01", this = "CAnimBlendAssociation")]
    pub fn update_time(self, _a: f32, _b: f32) -> u8 {
        if !self.flags().byte_intersects(AnimFlags::IS_PLAYING) {
            return 1;
        }
        let h = hier(self);
        let total = x(h.total_time().read());
        if !x(self.current_time().read()).fcom(total).c0() {
            self.flags().byte_remove(AnimFlags::IS_PLAYING);
            return 1;
        }
        let t = x(self.time_step().read()).fadd_m(self.current_time().read()).to_f32();
        self.current_time().write(t);
        if x(t).fcom(x(h.total_time().read())).c0() {
            return 1;
        }
        let fl = flags(self);
        if fl & 2 != 0 {
            self.current_time().write(x(t).fsub_m(h.total_time().read()).to_f32());
            return 1;
        }
        self.current_time().write(f32::from_bits(h.total_time().read().to_bits()));
        if fl & 8 != 0 {
            self.flags().write(AnimFlags::from_bits_retain(fl | 4));
            self.blend_delta().write(f32::from_bits(0xC080_0000));
        }
        if self.callback_type().read() as u32 == 1 {
            self.callback_type().write(0);
            call_assoc_callback(self.callback_func().ptr().cast::<u32>().read(), self.ptr(), self.callback_data().ptr().cast::<u32>().read());
            call_set_finish_callback(self.ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        1
    }

    /// `CAnimBlendAssociation::UpdateBlend(float mult)` (0x4D1490): `blend += delta * mult`; blended out
    /// while fading (delta < 0): blend and delta 0, and with flag 4 the callback (finish or delete) is
    /// called, reset to the default callback and the association deletes itself (AL = 0); above 1 the
    /// blend is clamped (and a positive delta cleared). AL = 1 otherwise.
    #[hook(addr = 0x4D1490, conv = thiscall, name = "CAnimBlendAssociation::UpdateBlend", expect = "D9 44 24 04 56", this = "CAnimBlendAssociation")]
    pub fn update_blend(self, mult: f32) -> u8 {
        let b = x(mult).fmul_m(self.blend_delta().read()).fadd_m(self.blend_amount().read());
        self.blend_amount().write(b.to_f32());
        let zero = sa_math::x87::X87::zero();
        if !b.fcom(zero).test_parity(0x41) && !x(self.blend_delta().read()).fcom(zero).test_parity(5) {
            // blended out
            self.blend_amount().write(0.0);
            if !x(self.blend_delta().read()).fcom(zero).test_parity(5) {
                self.blend_delta().write(0.0);
            }
            if self.flags().byte_intersects(AnimFlags::IS_BLEND_AUTO_REMOVE) {
                let ty = self.callback_type().read() as u32;
                if ty == 2 || ty == 1 {
                    call_assoc_callback(self.callback_func().ptr().cast::<u32>().read(), self.ptr(), self.callback_data().ptr().cast::<u32>().read());
                    if self.callback_type().read() as u32 == 2 {
                        call_set_delete_callback(self.ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                    } else {
                        call_set_finish_callback(self.ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                    }
                }
                assoc_vdelete(self.ptr(), 1);
                return 0;
            }
        }
        if x(self.blend_amount().read()).fcom(sa_math::x87::X87::one()) == sa_math::x87::Cmp::Greater {
            self.blend_amount().write(1.0);
            if x(self.blend_delta().read()).fcom(zero) == sa_math::x87::Cmp::Greater {
                self.blend_delta().write(0.0);
            }
        }
        1
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_ANIM_BLEND_ASSOCIATION_UPDATE_TIME_STEP,
    HOOK_ANIM_BLEND_ASSOCIATION_UPDATE_TIME,
    HOOK_ANIM_BLEND_ASSOCIATION_UPDATE_BLEND,
    HOOK_ANIM_BLEND_ASSOCIATION_CONSTRUCTOR0,
    HOOK_ANIM_BLEND_ASSOCIATION_ALLOCATE_ANIM_BLEND_NODE_ARRAY,
    HOOK_ANIM_BLEND_ASSOCIATION_FREE_ANIM_BLEND_NODE_ARRAY,
    HOOK_ANIM_BLEND_ASSOCIATION_REFERENCE_ANIM_BLOCK,
    HOOK_ANIM_BLEND_ASSOCIATION_SET_CURRENT_TIME,
    HOOK_ANIM_BLEND_ASSOCIATION_SYNC_ANIMATION,
    HOOK_ANIM_BLEND_ASSOCIATION_GET_NODE,
    HOOK_ANIM_BLEND_ASSOCIATION_START,
    HOOK_ANIM_BLEND_ASSOCIATION_SET_BLEND_TO,
    HOOK_ANIM_BLEND_ASSOCIATION_SET_BLEND,
    HOOK_ANIM_BLEND_ASSOCIATION_SET_DELETE_CALLBACK,
    HOOK_ANIM_BLEND_ASSOCIATION_SET_FINISH_CALLBACK,
    HOOK_ANIM_BLEND_ASSOCIATION_INIT_CLUMP,
    HOOK_ANIM_BLEND_ASSOCIATION_INIT_ASSOC,
    HOOK_ANIM_BLEND_ASSOCIATION_INIT_STATIC,
    HOOK_ANIM_BLEND_ASSOCIATION_CONSTRUCTOR1,
    HOOK_ANIM_BLEND_ASSOCIATION_CONSTRUCTOR2,
    HOOK_ANIM_BLEND_ASSOCIATION_CONSTRUCTOR3,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_STATIC_CONSTRUCTOR1,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_ALLOCATE_SEQUENCE_ARRAY,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_FREE_SEQUENCE_ARRAY,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_STATIC_DTOR,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_STATIC_INIT,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_STATIC_CONSTRUCTOR2,
    HOOK_ANIM_BLEND_STATIC_ASSOCIATION_STATIC_DELETING_DTOR,
];
