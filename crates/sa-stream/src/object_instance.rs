//! `CFileLoader::LoadObjectInstance(CFileObjectInstance*, const char*)` (0x538090), the IPL
//! `inst` entry → entity, ported from the 1.0 US bytes (gta-reversed `FileLoader.cpp` as the reading
//! aid; the bytes win). The SEH frame of the `new` calls is not reproduced.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::bindings::building_ctor;
use crate::bindings::building_new;
use crate::bindings::is_object_glass;
use crate::bindings::placeable_allocate_matrix as allocate_matrix;
use crate::bindings::simple_transform_update_matrix as update_matrix;
use crate::bindings::set_matrix_for_train_crossing;
use sa_core::bindings::matrix_set_rotate_z_only as set_rotate_z_only;
use sa_core::bindings::rect_restrict;
use crate::bindings::allocate_static_matrix;
use crate::modelinfo::model_indices::MI_TRAINCROSSING;
use crate::shared::model_infos;
use crate::views::{BaseModelInfo, ColModelFlags, FileObjectInstance, FileObjectInstanceFlags};
use sa_core::rdata;
use sa_core::view::{Field, View};
use sa_core::views::{Entity, EntityFlags, Vector};
orig! {
    /// `CDummy::operator new(size)` (0x5326E0)
    fn dummy_new(size: u32) -> GPtr<u8> = cdecl 0x5326E0 => unported;
    /// `CDummyObject::CDummyObject()` (0x59EA00)
    fn dummy_object_ctor(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x59EA00 => unported;
    /// `CAnimatedBuilding::CAnimatedBuilding()` (0x537A10)
    fn animated_building_ctor(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x537A10 => unported;
    /// virtual `CEntity::SetModelIndexNoCreate(uint32)` (+0x18)
    fn set_model_index_no_create(this: GPtr<u8>, model: u32) = thiscall vslot 0x18 => unported;
    /// virtual `CEntity::GetBoundRect()` (+0x24, the CRect returned through a hidden pointer)
    fn get_bound_rect(this: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// virtual `CBaseModelInfo::GetModelType()` (+0x10, AL)
    fn model_type(this: GPtr<u8>) -> u8 = thiscall vslot 0x10 => unported;
    /// `CMatrix::SetRotate(const CQuaternion&)` (0x59BBF0)
    fn set_rotate_quat(m: GPtr<u8>, q: GPtr<u8>) = thiscall 0x59BBF0 => unported;
    /// `CColStore::GetBoundingBox(int32)` (0x410800)
    fn col_store_get_bounding_box(slot: u32) -> GPtr<u8> = cdecl 0x410800 => unported;
}

/// `_CIacos`.
const CI_ACOS: usize = 0x822380;

fn model_info(id: u32) -> Option<BaseModelInfo> {
    model_infos().at(id as usize).read()
}
fn matrix(e: Entity) -> GPtr<u8> {
    e.matrix().read().into()
}
/// The matrix, allocated (and set from the simple transform) when the entity has none.
fn ensure_matrix(e: Entity) {
    if e.matrix().read().is_none() {
        allocate_matrix(e.ptr());
        update_matrix(e.placement().ptr(), matrix(e));
    }
}

/// `CFileLoader::LoadObjectInstance(CFileObjectInstance*, const char*)` (0x538090): NULL without a model
/// info. A model with object data (+0x10 != -1) makes a `CDummyObject` (invisible when it is glass that
/// is not of glass type 2: flags +0x12 & 0x7800 != 0x2800); else a `CAnimatedBuilding` (clump model with
/// an anim blend, byte +0x13 bit 0) or a `CBuilding` (don't-cast-shadows from model flag 0x10, invisible
/// below draw distance 2). Rotation: when |x| > 0.05, |y| > 0.05, or (don't stream, x != 0, y != 0) the
/// negated quaternion through a static matrix; else the heading `acos(w) * (z < 0 ? 2 : -2)` (matrix
/// `SetRotateZOnly` or the transform's heading). Position, the flags, area, LOD index; the train
/// crossing model gets its static matrix set; the collision model restricts its slot's area to the
/// bound rect (or clears uses-collision without volumes) and marks the entity underwater when its box
/// bottom is below 0.
#[hook(addr = 0x538090, conv = cdecl, name = "CFileLoader::LoadObjectInstance-inst", expect = "6A FF 68 31 C9 83 00 64 A1 00",
       route = "L2", hazards = "heap-writes,x87-transcendental", recs = "new-game")]
pub fn load_object_instance(inst: GPtr<u8>, _name: GPtr<u8>) -> GPtr<u8> {
    let inst = FileObjectInstance::from(inst);
    let id = inst.model_id().read() as u32;
    let Some(mi) = model_info(id) else {
        return GPtr::NULL;
    };
    let e;
    if mi.object_info_index().read() != -1 {
        let p = dummy_new(0x38);
        e = Entity::from(if p.is_null() { p } else { dummy_object_ctor(p) });
        set_model_index_no_create(e.ptr(), inst.model_id().read() as u32);
        if is_object_glass(e.ptr()) != 0 {
            let mi2 = model_infos().at(e.model_index().read() as i16 as i32 as u32 as usize).get();
            if mi2.flags().read().bits() as u32 & 0x7800 != 0x2800 {
                e.flags().update(|f| f - EntityFlags::IS_VISIBLE);
            }
        }
    } else {
        let animated = model_type(mi.ptr()) == 5 && mi.flags_lower_byte().read() & 1 != 0;
        let p = building_new(0x38);
        e = Entity::from(if p.is_null() {
            p
        } else if animated {
            animated_building_ctor(p)
        } else {
            building_ctor(p)
        });
        set_model_index_no_create(e.ptr(), inst.model_id().read() as u32);
        if mi.flags_upper_byte().read() & 0x10 != 0 {
            e.flags().update(|f| f | EntityFlags::DONT_CAST_SHADOWS_ON);
        }
        let dd = mi.draw_distance().read();
        if dd < rdata::TWO.get() {
            e.flags().update(|f| f - EntityFlags::IS_VISIBLE);
        }
    }
    let lim = rdata::ONE_TWENTIETH.get();
    let zero = rdata::ZERO.get();
    let rotation = Vector::from(inst.rotation().ptr());
    let w = Field::<f32>::at(inst.rotation().ptr().byte_add(12));
    let (rx, ry) = (rotation.x().read(), rotation.y().read());
    // `fabs; fcomp; test ah, 0x41; je` = greater (ordered)
    let quat = X87::from_f32(rx).fabs().to_f64() > f64::from(lim)
        || X87::from_f32(ry).fabs().to_f64() > f64::from(lim)
        || (inst.instance_type().read().contains(FileObjectInstanceFlags::DONT_STREAM) && rx != zero && ry != zero);
    if quat {
        for c in [rotation.x(), rotation.y(), rotation.z()] {
            c.write(X87::from_f32(c.read()).fchs().to_f32());
        }
        allocate_static_matrix(e.ptr());
        let mut q = [rotation.x().bits().read(), rotation.y().bits().read(), rotation.z().bits().read(), X87::from_f32(w.read()).to_f32().to_bits()];
        ensure_matrix(e);
        set_rotate_quat(matrix(e), GPtr::from_raw(q.as_mut_ptr()).cast());
    } else {
        let a = X87::from_f64_exact(sa_core::orig::x87_unary(CI_ACOS, f64::from(w.read())));
        let rz = rotation.z().read();
        let h = if rz < zero { a.fdouble() } else { a.fmul_m(rdata::MINUS_TWO.get()) }.to_f32();
        if e.matrix().read().is_some() {
            set_rotate_z_only(matrix(e), h);
        } else {
            e.placement().heading().write(h);
        }
    }
    let pos = e.position();
    let src = inst.position();
    for (dst, c) in [(pos.x(), src.x()), (pos.y(), src.y()), (pos.z(), src.z())] {
        dst.write(X87::from_f32(c.read()).to_f32());
    }
    let fl = inst.instance_type().read();
    if fl.contains(FileObjectInstanceFlags::UNDERWATER) {
        e.flags().update(|f| f | EntityFlags::UNDERWATER);
    }
    if fl.contains(FileObjectInstanceFlags::TUNNEL) {
        e.flags().update(|f| f | EntityFlags::TUNNEL);
    }
    if fl.contains(FileObjectInstanceFlags::TUNNEL_TRANSITION) {
        e.flags().update(|f| f | EntityFlags::TUNNEL_TRANSITION);
    }
    if fl.contains(FileObjectInstanceFlags::REDUNDANT_STREAM) {
        e.flags().update(|f| f | EntityFlags::UNIMPORTANT_STREAM);
    }
    e.area_code().write(fl.bits() as u8);
    e.lod_index().write(inst.lod_instance_index().read());
    if inst.model_id().read() as u32 == u32::from(MI_TRAINCROSSING.get()) {
        ensure_matrix(e);
        allocate_static_matrix(e.ptr());
        ensure_matrix(e);
        set_matrix_for_train_crossing(matrix(e), f32::from_bits(0x3FAC_E9CC));
    }
    let cm = model_infos().at(e.model_index().read() as i16 as i32 as u32 as usize).get().col_model().read();
    if let Some(cm) = cm {
        if !cm.flags().read().contains(ColModelFlags::HAS_COLLISION_VOLUMES) {
            e.flags().update(|f| f - EntityFlags::USES_COLLISION);
        } else {
            let slot = cm.col_slot().read();
            if slot != 0 {
                let mut rect = [0u32; 4];
                let r = get_bound_rect(e.ptr(), GPtr::from_raw(rect.as_mut_ptr()).cast());
                let bb = col_store_get_bounding_box(u32::from(slot));
                rect_restrict(bb, r);
            }
        }
        let pos = e.position();
        let mcm = mi.col_model().get();
        if X87::from_f32(mcm.bound_box().min().z().read()).fadd_m(pos.z().read()).to_f64() < f64::from(zero) {
            e.flags().update(|f| f | EntityFlags::UNDERWATER);
        }
    }
    e.ptr()
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_LOAD_OBJECT_INSTANCE];
