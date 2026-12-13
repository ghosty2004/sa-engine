//! ANIM: `CAnimBlendAssocGroup` (PORT-ANIM-INPUT). Ported from the 1.0 US bytes (gta-reversed
//! `AnimBlendAssocGroup.cpp` as a reading aid, `docs/re/specs/ANIM/CAnimBlendAssocGroup.md`). See
//! `docs/arch/anim-input-port.md`.
//!
//! Layout (0x14): +0x0 `m_AnimBlock` (`CAnimBlock*`), +0x4 `m_Anims` (`CAnimBlendStaticAssociation[]`
//! from `new[]`, count at [-4]), +0x8 `m_NumAnims`, +0xC `m_IdOffset`, +0x10 `m_GroupID`.
//! The SEH frames of the creators/copiers (around the array construction and `operator new`) are not
//! built: they only matter when a constructor throws, which these never do.

use crate::views::AnimBlendStaticAssociation;
use sa_core::view::View;
use crate::views::AnimBlock;
use crate::views::AnimBlendAssocGroup;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::orig;

use crate::assoc::call_static_init;
use crate::common::{g, rd, wr};
use crate::manager::{
    ANIMATIONS, call_get_animation_block, destroy_temp_clump, model_create_instance, rp_anim_blend_clump_init,
    uncompress_animation_call,
};
use crate::sequence::{crt_free, eh_vector_ctor, get_uppercase_key, operator_new};
use sa_core::shared_globals::LAST_POSITION_SEARCHED;

sa_core::globals! {
    list GLOBALS;
}

pub use sa_core::bindings::get_model_info as get_model_info_by_name;
pub use crate::bindings::assoc_group_destroy_associations as call_destroy_associations;
pub use crate::bindings::assoc_group_get_animation as call_get_animation_name;
pub use crate::bindings::anim_get_animation as manager_get_animation_name;
orig! {
    /// the static association's vector deleting AnimBlendAssocGroup::destructor_port(vtable slot 0)
    pub fn static_vdelete(this: GPtr<u8>, fl: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CAnimBlendAssocGroup::CreateAssociations(const char*)` (0x4CE220)
    pub fn call_create_associations_1(this: GPtr<u8>, block: GPtr<u8>) = thiscall 0x4CE220 => AnimBlendAssocGroup::create_associations_1_port;
    /// `CAnimBlendAssociation::CAnimBlendAssociation(CAnimBlendStaticAssociation&)` (0x4CF080)
    pub fn assoc_constructor3(this: GPtr<u8>, src: GPtr<u8>) -> GPtr<u8> = thiscall 0x4CF080 => crate::views::AnimBlendAssociation::constructor3_port;
    /// `CModelInfo::GetModelInfoFromHashKey(uint32, int32*)` (0x4C59B0)
    pub fn get_model_info_from_hash_key(key: u32, idx: GPtr<i32>) -> GPtr<u8> = cdecl 0x4C59B0 => unported;
}

#[inline]
fn anims(g: GPtr<u8>) -> GPtr<u8> {
    rd::<GPtr<u8>>(g, 4)
}
#[inline]
fn sa(g: GPtr<u8>, i: i32) -> AnimBlendStaticAssociation {
    AnimBlendStaticAssociation::from(anims(g).byte_add(i as isize * 0x14))
}

/// `CAnimBlendAssocGroup::GetNumAnimations()` (0x45B050): `mov eax, [ecx+8]; ret` (not hookable).
#[sa_core::native(addr = 0x45B050, conv = thiscall, name = "CAnimBlendAssocGroup::GetNumAnimations")]
pub fn get_num_animations(this: GPtr<u8>) -> i32 {
    let anim_blend_assoc_group = AnimBlendAssocGroup::from(this);
    anim_blend_assoc_group.num_anims().read() as i32
}

/// `CAnimBlendAssocGroup::GetAnimBlock()` (0x45B060): `mov eax, [ecx]; ret` (not hookable).
#[sa_core::native(addr = 0x45B060, conv = thiscall, name = "CAnimBlendAssocGroup::GetAnimBlock")]
pub fn get_anim_block(this: GPtr<u8>) -> GPtr<u8> {
    let anim_blend_assoc_group = AnimBlendAssocGroup::from(this);
    GPtr::<u8>::from(anim_blend_assoc_group.anim_block().read())
}

#[hook]
impl AnimBlendAssocGroup {
    /// `CAnimBlendAssocGroup::CAnimBlendAssocGroup()` (0x4CDE70): block, anims, count, offset 0, group -1.
    #[hook(addr = 0x4CDE70, conv = thiscall, name = "CAnimBlendAssocGroup::Constructor", expect = "8B C1 33 C9 89 08", this = "CAnimBlendAssocGroup")]
    pub fn constructor(self) -> GPtr<u8> {
        self.anim_block().write(None);
        self.anims().write(None);
        self.num_anims().write(0);
        self.id_offset().write(0);
        self.group_id().ptr().cast::<i32>().write(-1);
        self.ptr()
    }

    /// `CAnimBlendAssocGroup::InitEmptyAssociations(RpClump*)` (0x4CDFB0): every static association without
    /// a sequence array is `Init(clump, its hierarchy)`.
    #[hook(addr = 0x4CDFB0, conv = thiscall, name = "CAnimBlendAssocGroup::InitEmptyAssociations", expect = "53 56 8B F1 8B 46 08", this = "CAnimBlendAssocGroup")]
    pub fn init_empty_associations(self, clump: GPtr<u8>) {
        let mut i = 0;
        while i < self.num_anims().read() as i32 {
            let s = sa(self.ptr(), i);
            if rd::<u32>(s.ptr(), 0xC) == 0 {
                call_static_init(s.ptr(), clump, rd::<GPtr<u8>>(s.ptr(), 0x10));
            }
            i += 1;
        }
    }
}

/// The inlined `delete[] m_Anims` (vector deleting destructor through the first element's vtable when
/// the count is non-zero, else `free(m_Anims - 4)`).
fn delete_anims(this: GPtr<u8>) -> bool {
    let a = anims(this);
    if a.is_null() {
        return false;
    }
    if rd::<u32>(a, -4) != 0 {
        static_vdelete(a, 3);
    } else {
        crt_free(a.byte_add(-4));
    }
    true
}

#[hook]
impl AnimBlendAssocGroup {
    /// `CAnimBlendAssocGroup::DestroyAssociations()` (0x4CDFF0): `delete[] m_Anims`, anims and count 0.
    #[hook(addr = 0x4CDFF0, conv = thiscall, name = "CAnimBlendAssocGroup::DestroyAssociations", expect = "56 8B F1 8B 4E 04", this = "CAnimBlendAssocGroup")]
    pub fn destroy_associations(self) {
        if delete_anims(self.ptr()) {
            self.anims().write(None);
            self.num_anims().write(0);
        }
    }

    /// `CAnimBlendAssocGroup::~CAnimBlendAssocGroup()` (0x4CE1D0): as `DestroyAssociations`.
    #[hook(addr = 0x4CE1D0, conv = thiscall, name = "CAnimBlendAssocGroup::Destructor", expect = "56 8B F1 8B 4E 04", this = "CAnimBlendAssocGroup")]
    pub fn destructor(self) {
        AnimBlendAssocGroup::destroy_associations_port(self);
    }

    /// `CAnimBlendAssocGroup::GetAnimation(const char*)` (0x4CE040): the static association whose
    /// hierarchy's hash equals `CKeyGen::GetUppercaseKey(name)`, else null.
    #[hook(addr = 0x4CE040, conv = thiscall, name = "CAnimBlendAssocGroup::GetAnimation-Name", expect = "8B 44 24 04 53", this = "CAnimBlendAssocGroup")]
    pub fn get_animation_name(self, name: GPtr<u8>) -> GPtr<u8> {
        let key = get_uppercase_key(name);
        let n = self.num_anims().read() as i32;
        let mut i = 0;
        while i < n {
            if rd::<u32>(sa(self.ptr(), i).blend_hier().get().ptr(), 0) == key {
                return sa(self.ptr(), i).ptr();
            }
            i += 1;
        }
        GPtr::NULL
    }

    /// `CAnimBlendAssocGroup::GetAnimation(int32 id)` (0x4CE090): `&m_Anims[id - m_IdOffset]`, unchecked.
    #[hook(addr = 0x4CE090, conv = thiscall, name = "CAnimBlendAssocGroup::GetAnimation-AnimationId", expect = "8B 51 0C 8B 44 24 04", this = "CAnimBlendAssocGroup")]
    pub fn get_animation_id(self, id: i32) -> GPtr<u8> {
        anims(self.ptr()).byte_add((id.wrapping_sub(self.id_offset().read() as i32) as isize).wrapping_mul(0x14))
    }
}

/// `new CAnimBlendAssociation(*s)` after `UncompressAnimation(s->hier)`; null for a null `s`.
fn copy(s: GPtr<u8>) -> GPtr<u8> {
    if s.is_null() {
        return GPtr::NULL;
    }
    uncompress_animation_call(rd::<GPtr<u8>>(s, 0x10));
    let p = operator_new(0x3C);
    if p.is_null() {
        return GPtr::NULL;
    }
    assoc_constructor3(p, s)
}

#[hook]
impl AnimBlendAssocGroup {
    /// `CAnimBlendAssocGroup::CopyAnimation(const char*)` (0x4CE0B0).
    #[hook(addr = 0x4CE0B0, conv = thiscall, name = "CAnimBlendAssocGroup::CopyAnimation-Name", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn copy_animation_name(self, name: GPtr<u8>) -> GPtr<u8> {
        copy(call_get_animation_name(self.ptr(), name))
    }

    /// `CAnimBlendAssocGroup::CopyAnimation(int32 id)` (0x4CE130).
    #[hook(addr = 0x4CE130, conv = thiscall, name = "CAnimBlendAssocGroup::CopyAnimation-AnimationId", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn copy_animation_id(self, id: i32) -> GPtr<u8> {
        copy(AnimBlendAssocGroup::get_animation_id_port(self, id))
    }

    /// `CAnimBlendAssocGroup::GetAnimationId(const char*)` (0x4CE1B0): the anim id (sign-extended) or -1.
    #[hook(addr = 0x4CE1B0, conv = thiscall, name = "CAnimBlendAssocGroup::GetAnimationId", expect = "8B 44 24 04 50", this = "CAnimBlendAssocGroup")]
    pub fn get_animation_id_by_name(self, name: GPtr<u8>) -> i32 {
        let s = call_get_animation_name(self.ptr(), name);
        if s.is_null() { -1 } else { i32::from(rd::<i16>(s, 6)) }
    }
}

/// `new CAnimBlendStaticAssociation[n]` (count prefix; `eh vector constructor iterator`), m_Anims set,
/// m_NumAnims 0.
fn new_anims(this: GPtr<u8>, n: u32) {
    let anim_blend_assoc_group = AnimBlendAssocGroup::from(this);
    let p = operator_new(n.wrapping_mul(0x14).wrapping_add(4));
    let a = if p.is_null() {
        GPtr::NULL
    } else {
        wr::<u32>(p, 0, n);
        eh_vector_ctor(p.byte_add(4), 0x14, n, 0x4CE940, 0x4CEC00);
        p.byte_add(4)
    };
    anim_blend_assoc_group.anims().set_raw(a);
    anim_blend_assoc_group.num_anims().write(0);
}

#[inline]
fn hier_of(blk: AnimBlock, i: i32) -> GPtr<u8> {
    g::<u8>(ANIMATIONS).byte_add((blk.first_anim_idx().read().wrapping_add(i)) as isize * 0x18)
}

/// Sets the anim id (`m_IdOffset + k`) and group id of static association `s`.
fn set_ids(this: GPtr<u8>, s: GPtr<u8>, k: i32) {
    wr::<u16>(s, 6, rd::<u16>(this, 0xC).wrapping_add(k as u16));
    wr::<u16>(s, 8, rd::<u16>(this, 0x10));
}

#[hook]
impl AnimBlendAssocGroup {
    /// `CAnimBlendAssocGroup::CreateAssociations(const char* blockName)` (0x4CE220): one static association
    /// per animation of the block whose model (by the hierarchy's name hash) exists, built on a temporary
    /// instance of that model; the count ends as the block's animation count.
    #[hook(addr = 0x4CE220, conv = thiscall, name = "CAnimBlendAssocGroup::CreateAssociations-1", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn create_associations_1(self, block_name: GPtr<u8>) {
        if delete_anims(self.ptr()) {
            self.anims().write(None);
            self.num_anims().write(0);
        }
        let blk = AnimBlock::from(call_get_animation_block(block_name));
        self.anim_block().write(blk.into());
        new_anims(self.ptr(), blk.num_anims().read());
        let mut i = 0;
        while i < self.anim_block().get().num_anims().read() as i32 {
            let h = hier_of(AnimBlock::from(self.anim_block().get().ptr()), i);
            let mi = get_model_info_from_hash_key(rd::<u32>(h, 0), GPtr::NULL);
            if !mi.is_null() {
                let clump = model_create_instance(mi);
                rp_anim_blend_clump_init(clump);
                call_static_init(sa(self.ptr(), i).ptr(), clump, h);
                destroy_temp_clump(clump);
                set_ids(self.ptr(), sa(self.ptr(), i).ptr(), i);
            }
            self.num_anims().write(self.num_anims().read().wrapping_add(1));
            i += 1;
        }
        self.num_anims().write(self.anim_block().get().num_anims().read());
    }

    /// `CAnimBlendAssocGroup::CreateAssociations(const char* block, const char* animNames,
    /// const char* objectNames, uint32 stride)` (0x4CE3B0): without object names `CreateAssociations(block)`;
    /// else each animation of the block is matched (last match wins) by name hash against the anim names
    /// and built on a temporary instance of the object with the same index (appended; ids `offset + j`).
    #[hook(addr = 0x4CE3B0, conv = thiscall, name = "CAnimBlendAssocGroup::CreateAssociations-3", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn create_associations_3(self, block_name: GPtr<u8>, anim_names: GPtr<u8>, obj_names: GPtr<u8>, stride: u32) {
        if obj_names.is_null() {
            call_create_associations_1(self.ptr(), block_name);
            return;
        }
        if !anims(self.ptr()).is_null() {
            call_destroy_associations(self.ptr());
        }
        let blk = AnimBlock::from(call_get_animation_block(block_name));
        self.anim_block().write(blk.into());
        new_anims(self.ptr(), blk.num_anims().read());
        let mut j = 0;
        while j < self.anim_block().get().num_anims().read() as i32 {
            let h = hier_of(AnimBlock::from(self.anim_block().get().ptr()), j);
            let mut found = -1i32;
            let mut k = 0;
            let mut name = anim_names;
            while k < self.anim_block().get().num_anims().read() as i32 {
                let hash = rd::<u32>(h, 0);
                if get_uppercase_key(name) == hash {
                    found = k;
                }
                name = name.byte_add(stride as isize);
                k += 1;
            }
            if found != -1 {
                LAST_POSITION_SEARCHED.ptr().cast::<u32>().write(0);
                let obj = obj_names.byte_add((found as u32).wrapping_mul(stride) as i32 as isize);
                let mi = get_model_info_by_name(obj, GPtr::NULL);
                if !mi.is_null() {
                    let clump = model_create_instance(mi);
                    rp_anim_blend_clump_init(clump);
                    let n = self.num_anims().read() as i32;
                    call_static_init(sa(self.ptr(), n).ptr(), clump, h);
                    destroy_temp_clump(clump);
                    let n = self.num_anims().read() as i32;
                    set_ids(self.ptr(), sa(self.ptr(), n).ptr(), j);
                    self.num_anims().write((self.num_anims().read() as i32 + 1) as u32);
                }
            }
            j += 1;
        }
    }

    /// `CAnimBlendAssocGroup::CreateAssociations(const char* blockName, RpClump* clump)` (0x4CE5C0, REA):
    /// every animation of the block on `clump`; ids `offset + i`.
    #[hook(addr = 0x4CE5C0, conv = thiscall, name = "CAnimBlendAssocGroup::CreateAssociations-", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn create_associations_clump(self, block_name: GPtr<u8>, clump: GPtr<u8>) {
        if delete_anims(self.ptr()) {
            self.anims().write(None);
            self.num_anims().write(0);
        }
        let blk = AnimBlock::from(call_get_animation_block(block_name));
        self.anim_block().write(blk.into());
        new_anims(self.ptr(), blk.num_anims().read());
        let mut i = 0;
        while i < self.anim_block().get().num_anims().read() as i32 {
            let h = hier_of(AnimBlock::from(self.anim_block().get().ptr()), i);
            call_static_init(sa(self.ptr(), i).ptr(), clump, h);
            set_ids(self.ptr(), sa(self.ptr(), i).ptr(), i);
            self.num_anims().write(self.num_anims().read().wrapping_add(1));
            i += 1;
        }
        self.num_anims().write(self.anim_block().get().num_anims().read());
    }

    /// `CAnimBlendAssocGroup::CreateAssociations(const char* block, RpClump*, char** names, int32 n)`
    /// (0x4CE6E0): one static association per name (by `CAnimManager::GetAnimation(name, block)`; an
    /// empty name gets anim id -1 and no init); the count ends as `n`.
    #[hook(addr = 0x4CE6E0, conv = thiscall, name = "CAnimBlendAssocGroup::CreateAssociations-2", expect = "64 A1 00 00 00 00", this = "CAnimBlendAssocGroup")]
    pub fn create_associations_2(self, block_name: GPtr<u8>, clump: GPtr<u8>, names: GPtr<u8>, n: i32) {
        if delete_anims(self.ptr()) {
            self.anims().write(None);
            self.num_anims().write(0);
        }
        let blk = call_get_animation_block(block_name);
        self.anim_block().write(blk.into());
        new_anims(self.ptr(), n as u32);
        let mut i = 0;
        while i < n {
            let nm = rd::<GPtr<u8>>(names, i as isize * 4);
            let s = sa(self.ptr(), i);
            if rd::<u8>(nm, 0) != 0 {
                let h = manager_get_animation_name(nm, self.anim_block().get().ptr());
                call_static_init(s.ptr(), clump, h);
                wr::<u16>(s.ptr(), 6, rd::<u16>(self.ptr(), 0xC).wrapping_add(i as u16));
            } else {
                wr::<i16>(s.ptr(), 6, -1);
            }
            wr::<u16>(s.ptr(), 8, self.group_id().ptr().cast::<u16>().read());
            self.num_anims().write(self.num_anims().read().wrapping_add(1));
            i += 1;
        }
        self.num_anims().write(n as u32);
    }

    /// `CAnimBlendAssocGroup::IsCreated()` (0x4D37A0): `m_Anims != 0` (EAX 0/1).
    #[hook(addr = 0x4D37A0, conv = thiscall, name = "CAnimBlendAssocGroup::IsCreated", expect = "8B 51 04 33 C0", this = "CAnimBlendAssocGroup")]
    pub fn is_created(self) -> u32 {
        u32::from(!anims(self.ptr()).is_null())
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_ANIM_BLEND_ASSOC_GROUP_CONSTRUCTOR,
    HOOK_ANIM_BLEND_ASSOC_GROUP_INIT_EMPTY_ASSOCIATIONS,
    HOOK_ANIM_BLEND_ASSOC_GROUP_DESTROY_ASSOCIATIONS,
    HOOK_ANIM_BLEND_ASSOC_GROUP_DESTRUCTOR,
    HOOK_ANIM_BLEND_ASSOC_GROUP_GET_ANIMATION_NAME,
    HOOK_ANIM_BLEND_ASSOC_GROUP_GET_ANIMATION_ID,
    HOOK_ANIM_BLEND_ASSOC_GROUP_COPY_ANIMATION_NAME,
    HOOK_ANIM_BLEND_ASSOC_GROUP_COPY_ANIMATION_ID,
    HOOK_ANIM_BLEND_ASSOC_GROUP_GET_ANIMATION_ID_BY_NAME,
    HOOK_ANIM_BLEND_ASSOC_GROUP_CREATE_ASSOCIATIONS_1,
    HOOK_ANIM_BLEND_ASSOC_GROUP_CREATE_ASSOCIATIONS_3,
    HOOK_ANIM_BLEND_ASSOC_GROUP_CREATE_ASSOCIATIONS_CLUMP,
    HOOK_ANIM_BLEND_ASSOC_GROUP_CREATE_ASSOCIATIONS_2,
    HOOK_ANIM_BLEND_ASSOC_GROUP_IS_CREATED,
];
