//! `CHandObject` (vtable 0x866EE0; batch `attr-8`): the constructor 0x59EEB0, `PreRender` 0x59ECD0 and `Render`
//! 0x59EE80, the hand models gang peds hold up when signalling on Grove Street. Layout (0x18C bytes): `CObject`, +0x17C
//! the ped, +0x180 the forearm bone index, +0x184 the ped's skin texture, +0x188 "matrices updated" flag. Ported from
//! the 1.0 US bytes (gta-reversed `HandObject.cpp` as a reading aid). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use super::common::{g, rd, wr};

use crate::bindings::entity_set_model_index;
use sa_core::bindings::matrix_ctor_rw as matrix_ctor_attach;
use crate::bindings::object_render;
use sa_core::bindings::entity_update_rp_hanim as entity_update_rp_h_anim;
use crate::bindings::entity_update_rw_frame;
use crate::bindings::matrix_dtor;
use sa_core::bindings::object_ctor;
use sa_core::bindings::object_set_is_static;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as rp_h_anim_hierarchy_get_matrix_array;
use sa_core::bindings::rp_hanim_id_get_index as rp_h_anim_id_get_index;
use crate::bindings::get_first_texture;
use crate::bindings::rw_tex_dictionary_find_hash_named_texture as tex_dict_find_hash_named_texture;
use crate::bindings::simple_transform_update_rw_matrix;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump as anim_hierarchy_from_skin_clump;
use sa_core::bindings::get_first_atomic;
use sa_core::bindings::matrix_assign;
use sa_core::bindings::matrix_update_rw_matrix;
use sa_core::bindings::rp_anim_blend_clump_init;
use sa_core::bindings::rp_material_set_texture;
use crate::views::HandObject;
use sa_core::views::EntityFlags;

/// `CModelInfo::ms_modelInfoPtrs`
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
/// `CTxdStore::ms_pTxdPool`
const TXD_POOL: usize = 0xC8800C;

pub fn model_info(mi: i32) -> GPtr<u8> {
    g::<GPtr<u8>>(MODEL_INFO_PTRS.wrapping_add((mi as usize).wrapping_mul(4))).read()
}

/// `CHandObject::CHandObject(int32 model, CPed* ped, bool left)` (0x59EEB0, thiscall, `ret 0xC`; entry `push -1;
/// jmp 0x407615`, the protection fragment pushes the SEH handler). `CObject()`, vtable 0x866EE0; the ped's skin
/// hierarchy, +0x17C = ped, the ped's `UpdateRpHAnim`, +0x180 = the bone index of id 0x21 (left) / 0x17 (right);
/// `SetModelIndex(model)`, `RpAnimBlendClumpInit`; +0x184 = the texture of the ped model's key (model info +4) in the
/// ped model's txd (its pool slot read even when the slot is free: then the dictionary pointer is read from address
/// 0, as in the original), else the dictionary's first texture. Entity flags +0x1C `(f & ~1) | 0x10000400`, status
/// (+0x36 high bits) 2, object type (+0x13C) 5, `SetIsStatic(false)`, the hand model's alpha (+0xC) 0xFF, +0x188 = 1.
#[hook(addr = 0x59EEB0, conv = thiscall, name = "FUN_0059eeb0", expect = "6A FF E9 5E 87 E6 FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "entry `push -1; jmp` into the protection fragment 0x407615")]
pub fn hand_object_ctor(this: GPtr<u8>, model: u32, ped: GPtr<u8>, left: u32) -> GPtr<u8> {
    let hand_object = HandObject::from(this);
    object_ctor(this);
    hand_object.vtable().write(0x866EE0);
    let h = anim_hierarchy_from_skin_clump(GPtr::from_addr(rd::<u32>(ped, 0x18) as usize));
    hand_object.ped().set_raw(ped);
    entity_update_rp_h_anim(ped);
    let bone = rp_h_anim_id_get_index(h, (if left as u8 != 0 { 0x21 } else { 0x17 }) as u32);
    hand_object.bone_index().write(bone as u32);
    entity_set_model_index(this, model);
    rp_anim_blend_clump_init(GPtr::from_addr(hand_object.rw_object().bits().read() as usize));
    let mi = model_info(rd::<i16>(ped, 0x22) as i32);
    let txd = rd::<i16>(mi, 0xA) as i32;
    let pool = g::<GPtr<u8>>(TXD_POOL).read();
    let flags = rd::<GPtr<u8>>(pool, 4);
    let slot = if rd::<u8>(flags, txd as isize) & 0x80 != 0 {
        GPtr::<u8>::NULL
    } else {
        rd::<GPtr<u8>>(pool, 0).byte_add((txd as isize).wrapping_mul(12))
    };
    let dict = rd::<u32>(slot, 0);
    let mut tex = GPtr::<u8>::addr(tex_dict_find_hash_named_texture(GPtr::from_addr(dict as usize), rd::<u32>(mi, 4))) as u32;
    hand_object.texture().bits().write(tex);
    if tex == 0 {
        tex = GPtr::<u8>::addr(get_first_texture(GPtr::from_addr(dict as usize))) as u32;
        hand_object.texture().bits().write(tex);
    }
    hand_object.flags().write(EntityFlags::from_bits_retain((hand_object.flags().read().bits() & !1) | 0x1000_0400));
    wr::<u8>(this, 0x36, (rd::<u8>(this, 0x36) & 7) | 0x10);
    wr::<u8>(this, 0x13C, 5);
    object_set_is_static(this, 0);
    wr::<u8>(model_info(model as i32), 0xC, 0xFF);
    hand_object.updated_matrices_array().write_raw(1);
    this
}

/// `CHandObject::PreRender()` (0x59ECD0, thiscall, SEH frame). The ped's skin hierarchy, its `UpdateRpHAnim`, ped
/// flag 0x800000 (+0x1C); the object's matrix = a `CMatrix` attached (not owned) to the bone's (+0x180) RwMatrix.
/// When +0x188 is set it is cleared; otherwise the RwMatrices from the next bone on get their right / up / at
/// vectors zeroed (at, up, right in that order) while the push / pop depth (node flags +8 bit 1 push, bit 0 pop;
/// 0x10-byte node infos at hierarchy +0x10) stays non-negative. Then the contact-surface brightness (+0x12C) is the
/// ped's; with an RwObject (+0x18) its frame's matrix (frame +0x10) is updated from the matrix or the simple
/// transform; `UpdateRwFrame`, `UpdateRpHAnim`.
#[hook(addr = 0x59ECD0, conv = thiscall, name = "CHandObject::PreRender", expect = "6A FF 68 E8 D1 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn hand_object_pre_render(this: GPtr<u8>) {
    let hand_object = HandObject::from(this);
    let h = anim_hierarchy_from_skin_clump(GPtr::from_addr(hand_object.ped().get().rw_object().bits().read() as usize));
    entity_update_rp_h_anim(GPtr::<u8>::from(hand_object.ped().read()));
    let ped = hand_object.ped().get();
    ped.flags().write(EntityFlags::from_bits_retain(ped.flags().read().bits() | 0x80_0000));
    let mats = rp_h_anim_hierarchy_get_matrix_array(h);
    let mut m = mats.byte_add((hand_object.bone_index().read() << 6) as i32 as isize);
    let mut tmp = [0u32; 0x12];
    let tp = GPtr::from_raw(tmp.as_mut_ptr()).cast::<u8>();
    matrix_ctor_attach(tp, m, 0);
    matrix_assign(GPtr::<u8>::from(hand_object.matrix().read()), tp);
    matrix_dtor(tp);
    let mut node = (hand_object.bone_index().read().wrapping_add(1) << 4) as usize;
    m = m.byte_add(0x40);
    if hand_object.updated_matrices_array().read_raw() != 0 {
        hand_object.updated_matrices_array().write_raw(0);
    } else {
        let mut depth: i32 = 0;
        loop {
            for off in [0x20isize, 0x10, 0] {
                wr::<u32>(m, off, 0);
                wr::<u32>(m, off + 4, 0);
                wr::<u32>(m, off + 8, 0);
            }
            let f = rd::<u32>(rd::<GPtr<u8>>(h, 0x10).byte_add(node as isize), 8);
            if f & 2 != 0 {
                depth += 1;
            } else if f & 1 != 0 {
                depth -= 1;
            }
            node = node.wrapping_add(0x10);
            m = m.byte_add(0x40);
            if depth < 0 {
                break;
            }
        }
    }
    let ped = hand_object.ped().get();
    hand_object.contact_surface_brightness().bits().write(ped.contact_surface_brightness().bits().read());
    let rw = hand_object.rw_object().read();
    if !rw.is_null() {
        let rwm = rd::<u32>(rw, 4).wrapping_add(0x10);
        let mx = GPtr::<u8>::from(hand_object.matrix().read());
        if mx.is_null() {
            simple_transform_update_rw_matrix(this.byte_add(4), GPtr::from_addr(rwm as usize));
        } else {
            matrix_update_rw_matrix(mx, GPtr::from_addr(rwm as usize));
        }
    }
    entity_update_rw_frame(this.into());
    entity_update_rp_h_anim(this);
}

/// `CHandObject::Render()` (0x59EE80, thiscall): the first atomic's geometry's (+0x18) first material (+0x20, [0])
/// gets the ped's texture (+0x184), then `CObject::Render` (tail jump).
#[hook(addr = 0x59EE80, conv = thiscall, name = "CHandObject::Render", expect = "56 8B F1 8B 46 18 50 E8",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn hand_object_render(this: GPtr<u8>) {
    let hand_object = HandObject::from(this);
    let a = get_first_atomic(GPtr::from_addr(hand_object.rw_object().bits().read() as usize));
    let geo = rd::<GPtr<u8>>(a, 0x18);
    let mat = rd::<u32>(rd::<GPtr<u8>>(geo, 0x20), 0);
    rp_material_set_texture(GPtr::from_addr(mat as usize), GPtr::from_addr(hand_object.texture().bits().read() as usize));
    object_render(this);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_HAND_OBJECT_CTOR, HOOK_HAND_OBJECT_PRE_RENDER, HOOK_HAND_OBJECT_RENDER];
