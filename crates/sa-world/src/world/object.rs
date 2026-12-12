//! CObject / CDummyObject / CHandObject / CCutsceneObject / CObjectData / pool new-delete leaves
//! (PORT-WORLD-2, helper A). Ported from the 1.0 US bytes (gta-reversed `Object.cpp`,
//! `CutsceneObject.cpp` as reading aids).

use sa_core::abi::HookReg;
use sa_core::game::{SCENE_WORLD, THE_PATHS};
use sa_core::mem::{GPtr, Global};
use sa_core::pool::OBJECT_POOL as OBJECT_POOL_PTR;
use sa_core::rdata::{self, ZERO};
use sa_core::view::{Array, Field, Place, View};
use sa_core::views::{Entity, EntityFlags, Matrix, PhysicalFlags, Vector};
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_stream::modelinfo::model_indices::{
    MI_BUOY, MI_CRANETROLLEY, MI_DOUBLESTREETLIGHTS, MI_FIRE_HYDRANT, MI_MAGNOCRANE, MI_MLAMPPOST,
    MI_QUARRYCRANE_ARM, MI_SAMSITE, MI_SAMSITE2, MI_SINGLESTREETLIGHTS1, MI_SINGLESTREETLIGHTS2,
    MI_SINGLESTREETLIGHTS3, MI_TRAFFICLIGHTS_MIAMI, MI_TRAFFICLIGHTS_TWOVERTICAL, MI_TRAFFICLIGHTS_VEGAS,
    MI_TRAINCROSSING, MI_TRAINCROSSING1, ModelIndex,
};
use sa_stream::shared::{model_infos, IPL_POOL};
use sa_stream::views::{BaseModelInfo, IplDef};

use super::common::{object_pool, x, ANIM_BLEND_CLUMP_OFFSET, SCRIPTS_FOR_BRAINS, WATER_CREATURE_MANAGER};
use super::entity::{
    deactivate_directional, matrix_heading, pool_index, remove_lights_affecting_object, set_ambient_colours,
    OBJECT_POOL,
};
use crate::views::{
    ColModel, ColModelFlags, ColPoint, CutsceneObject, DummyObject, HandObject, Object, ObjectData, ObjectFlags,
    ObjectType, Rope,
};

sa_core::globals! {
    list GLOBALS;
    /// `CRopes::ms_aRopes`
    pub static ROPES @ 0xB768B8: [u8; 8 * 0x328] = [0; 8 * 0x328];
    /// `CWorld::ms_listObjectsWithControlCode` (the list head)
    pub static OBJECTS_WITH_CONTROL_CODE @ 0xB9ACCC: GPtr<u8> = GPtr::NULL;
    /// `CObjectData::ms_aObjectInfo` (entry 0 is the default)
    pub static OBJECT_INFOS @ 0xBB4A90: [u8; 160 * 0x50] = [0; 160 * 0x50];
    /// `CObject::nNoTempObjects`
    pub static NO_TEMP_OBJECTS @ 0xBB4A70: u16 = 0;
    /// The keys of [`CAR_PIPE_MODEL_NAMES`], computed on first use
    pub static CAR_PIPE_MODEL_KEYS @ 0xBC4040: [u32; 6] = [0; 6];
    /// Whether [`CAR_PIPE_MODEL_KEYS`] holds the keys yet
    pub static CAR_PIPE_MODEL_KEYS_DONE @ 0xBC4058: u8 = 0;
    /// The names of the cutscene models that are cars (their atomics get the car pipe)
    pub static CAR_PIPE_MODEL_NAMES @ 0x8D0F68: [u32; 6] = [0x868AFC, 0x868AF0, 0x868AE4, 0x868AD8, 0x868AC8, 0x868ABC];
}

/// `CObject` pool slot size
const OBJECT_SLOT: i32 = 0x19C;
const OBJECT_VTABLE: u32 = 0x866F60;
const DUMMY_OBJECT_VTABLE: u32 = 0x866E78;
/// The door start angle of a door that has none yet.
const DOOR_ANGLE_UNSET: Global<f32> = rdata::MINUS_THOUSAND;
/// The height range and uprightness of an object to take cover behind.
const COVER_MAX_HEIGHT: Global<f32> = rdata::ONE_AND_A_QUARTER;
const COVER_MIN_HEIGHT: Global<f32> = rdata::THREE_QUARTERS;
const COVER_MIN_UP_Z: Global<f32> = rdata::NINE_TENTHS;
/// Object data with at least this mass makes the object immovable.
const IMMOVABLE_MASS: Global<f32> = rdata::NINETY_NINE_THOUSAND_NINE_HUNDRED_NINETY_EIGHT;
/// The centre of mass height of special response 8, of the bounding box's bottom.
const SWINGING_CENTRE_OF_MASS_SCALE: Global<f32> = rdata::FOUR_FIFTHS;
/// The centre of mass height of special types 1 / 2, of the bounding box's height.
const LOW_CENTRE_OF_MASS_SCALE: Global<f32> = rdata::ONE_FIFTH;
/// The half extent of the path links a train crossing lights around itself.
const TRAIN_CROSSING_LIGHTS_RANGE: Global<f32> = rdata::TWELVE;
/// `eModelInfoSpecialType` / `ModelInfoType` values the ports test.
const SPECIAL_TYPE_GLASS_TYPE_1: u16 = 1;
const SPECIAL_TYPE_GLASS_TYPE_2: u16 = 2;
const SPECIAL_TYPE_TAG: u16 = 11;
const MODEL_INFO_TYPE_TIME: u8 = 4;
const ENTITY_TYPE_OBJECT: u8 = 4;
/// `eObjectData` special collision responses.
const COL_RESPONSE_SWINGING_DOOR: u8 = 6;
const COL_RESPONSE_SLIDING_DOOR: u8 = 7;
const COL_RESPONSE_SWINGING: u8 = 8;
const COL_RESPONSE_INFINITE_MASS_NO_GRAVITY: u8 = 9;
/// The streamed scripts' model indices start here.
const STREAMED_SCRIPT_MODEL_BASE: i32 = 0x6676;
/// The object flags `CObject::Init` keeps.
const KEPT_ON_INIT: ObjectFlags = ObjectFlags::CAN_BE_ATTACHED_TO_MAGNET
    .union(ObjectFlags::FADING_IN2)
    .union(ObjectFlags::B0X08000000)
    .union(ObjectFlags::B0X10000000)
    .union(ObjectFlags::B0X20000000)
    .union(ObjectFlags::B0X40000000)
    .union(ObjectFlags::B0X80000000);
/// Both bits of [`Object::script_brain_status`].
const SCRIPT_BRAIN_BITS: ObjectFlags = ObjectFlags::from_bits_retain(0x30_0000);
/// The models `CObject::Init` marks as lamp posts.
const LAMP_POST_MODELS: [ModelIndex; 8] = [
    MI_TRAFFICLIGHTS_MIAMI,
    MI_MLAMPPOST,
    MI_SINGLESTREETLIGHTS1,
    MI_SINGLESTREETLIGHTS2,
    MI_SINGLESTREETLIGHTS3,
    MI_DOUBLESTREETLIGHTS,
    MI_TRAFFICLIGHTS_TWOVERTICAL,
    MI_TRAFFICLIGHTS_VEGAS,
];
/// The models `CObject::Init` puts on the control-code list (besides the garage doors).
const CONTROL_CODE_MODELS: [ModelIndex; 7] =
    [MI_SAMSITE, MI_SAMSITE2, MI_TRAINCROSSING, MI_TRAINCROSSING1, MI_MAGNOCRANE, MI_CRANETROLLEY, MI_QUARRYCRANE_ARM];
/// The car pipe callback `SetupCarPipeAtomicsForClump` runs on every atomic.
const SET_CAR_PIPE_CB: u32 = 0x5B1A90;

pub use crate::bindings::clear_blip_for_entity as radar_clear_blip_for_entity;
pub use crate::bindings::entity_attach_to_rw_object;
pub use crate::bindings::fire_extinguish;
pub use crate::bindings::path_set_links_bridge_lights;
pub use crate::bindings::physical_ctor;
pub use crate::bindings::physical_remove_and_add;
pub use crate::bindings::placeable_set_matrix;
pub use crate::bindings::remove_from_waiting_for_script_brain_array;
pub use crate::bindings::rope_release_picked_up_object;
pub use crate::bindings::ropes_find_rope as find_rope;
pub use crate::bindings::simple_transform_update_rw_matrix;
pub use sa_core::bindings::activate_directional;
pub use sa_core::bindings::cross_product;
pub use sa_core::bindings::get_uppercase_key as key_gen_get_uppercase_key;
pub use sa_core::bindings::matrix_update_rw_matrix as matrix_update_rw;
pub use sa_core::bindings::object_save_construct as save_structure_construct;
pub use sa_core::bindings::object_save_extract as save_structure_extract;
pub use sa_core::bindings::rp_anim_blend_clump_init;
pub use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as rp_h_anim_hierarchy_get_matrix_array;
pub use sa_stream::bindings::set_mission_doesnt_require_model;
pub use sa_stream::bindings::txd_add_ref as txd_store_add_ref;
pub use crate::bindings::world_add;
pub use crate::bindings::world_remove;
pub use sa_stream::bindings::model_info_add_ref;
pub use sa_stream::bindings::model_info_remove_ref;
pub use sa_stream::bindings::model_info_sways_in_wind;
pub use sa_stream::bindings::txd_store_remove_ref;
pub use crate::bindings::garages_is_model_index_a_door;
pub use crate::bindings::object_set_centre_of_mass;
pub use crate::bindings::physical_dtor as physical_destructor;
pub use crate::bindings::renderer_setup_lighting_for_entity as setup_lighting_for_entity;
pub use crate::bindings::world_process_vertical_line;
pub use sa_core::bindings::matrix_assign;
pub use sa_core::bindings::world_replace_normal_lights_with_scorched;
pub use sa_stream::bindings::include_entity_call as ipl_store_include_entity;
pub use sa_stream::bindings::is_cbpc_pipeline_attached;
orig! {
    /// `CColStore::RemoveRef(int32)` (0x4107D0)
    pub fn col_store_remove_ref(i: i32) = cdecl 0x4107D0 => unported;
    /// `CColStore::AddRef(int32)` (0x4107A0)
    pub fn col_store_add_ref(i: i32) = cdecl 0x4107A0 => unported;
    /// `WaterCreatureManager_c::TryToFreeUpWaterCreatures(int32)` (0x6E40E0)
    pub fn water_creatures_try_to_free_up(m: GPtr<u8>, n: i32) = thiscall 0x6E40E0 => unported;
    /// `CRopes::FindPickupHeight(CEntity*)` (0x556760, ST0)
    pub fn ropes_find_pickup_height(e: GPtr<u8>) -> f64 = cdecl 0x556760 => unported;
    /// scalar deleting destructor (vtable slot 0)
    pub fn entity_vdelete(e: GPtr<u8>, flag: i32) = thiscall vslot 0x0 => unported;
    /// `CEntity::SetIsStatic(bool)` (vtable slot 0x10)
    pub fn entity_vset_is_static(e: GPtr<u8>, v: u8) = thiscall vslot 0x10 => unported;
    /// `CObject::Explode()` (0x5A1340)
    pub fn object_explode(o: GPtr<u8>) = thiscall 0x5A1340 => crate::world::object_sam_site::object_explode;
    /// `CPool<CObject>::CreateAtRef(int32 handle)` (0x59F610)
    pub fn object_pool_create_at_ref(pool: GPtr<u8>, handle: i32) = thiscall 0x59F610 => unported;
    /// `CBaseModelInfo::AsAtomicModelInfoPtr` (vtable slot 4)
    pub fn model_info_as_atomic(mi: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x4 => unported;
    /// `CEntity::CreateRwObject()` (0x533D30)
    pub fn entity_create_rw_object(e: GPtr<u8>) = thiscall 0x533D30 => unported;
    /// `CObjectPool::New` (0x5A1C20, thiscall on the pool)
    pub fn object_pool_new(pool: GPtr<u8>) -> GPtr<u8> = thiscall 0x5A1C20 => unported;
}

/// The object pool's header pointer, as the calls on the pool take it.
fn object_pool_ptr() -> GPtr<u8> {
    OBJECT_POOL_PTR.get().cast()
}

/// The `CRopes::ms_aRopes` slot of `FindRope(this)` (no -1 test, original).
fn rope_of(object: Object) -> Rope {
    let i = find_rope(GPtr::from_addr((object.ptr().addr() as u32) as usize));
    Rope::from(ROPES.ptr()).offset(i as isize)
}

/// The RW frame's modelling matrix from the matrix (`CMatrix::UpdateRW`) or the placement
/// (`CSimpleTransform::UpdateRwMatrix`), when there is an RwObject.
fn update_rw_matrix(entity: Entity) {
    let rw = entity.rw_object().read();
    if rw.is_null() {
        return;
    }
    // the RwObject's parent frame and its modelling matrix (RenderWare's structures)
    let mat = sa_core::field::rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
    match entity.matrix().read() {
        None => {
            simple_transform_update_rw_matrix(entity.placement().into(), mat);
        }
        Some(m) => {
            matrix_update_rw(m.into(), mat);
        }
    }
}

/// The used, non-null object pool slots in index order over the pool and size read at entry (the
/// originals keep both in locals), with `f` deciding per object.
fn for_each_object(mut f: impl FnMut(Object)) {
    let pool = object_pool();
    let n = pool.size().read();
    let mut i = 0;
    while i < n {
        if !pool.is_free(i) {
            let o = pool.slot(i);
            if !o.is_null() {
                f(o);
            }
        }
        i += 1;
    }
}

/// `CWorld::Remove` then the scalar deleting destructor (vtable slot 0, flag 1).
pub fn remove_and_delete(o: GPtr<u8>) {
    world_remove(o);
    entity_vdelete(o, 1);
}

/// `CObject::CObject(model, false)` as inlined in `CObject::Create(int32, bool)`.
fn construct_inline(object: Object, model: u32) -> GPtr<u8> {
    physical_ctor(object.into());
    object.vtable().write(OBJECT_VTABLE);
    object.dummy_object().write(None);
    super::entity::set_model_index_no_create(object.into(), model);
    object.init();
    object.into()
}

#[hook]
impl Object {
    /// `CObject::operator new(uint32)`: `ms_pObjectPool->New()` (tail jump, size ignored).
    #[hook(addr = 0x5A1EE0, conv = cdecl, name = "new", expect = "8B 0D 9C 44 B7 00")]
    pub fn operator_new(_size: u32) -> GPtr<u8> {
        object_pool_new(object_pool_ptr())
    }

    /// `CObject::operator delete(void*)`: `ms_pObjectPool->Delete`.
    #[hook(addr = 0x5A1F20, conv = cdecl, name = "delete", expect = "8B 4C 24 04 56")]
    pub fn operator_delete(p: GPtr<u8>) {
        super::entity::pool_delete(object_pool_ptr(), p, OBJECT_SLOT);
    }

    /// `CObject::operator new(uint32, int32 handle)`: the slot `handle >> 8` of the object pool, claimed with the
    /// pool's `CreateAtRef(handle)`. Returns the slot.
    #[hook(addr = 0x5A1EF0, conv = cdecl, name = "new", expect = "8B 44 24 08 8B 0D 9C 44 B7 00")]
    pub fn operator_new_at(_size: u32, handle: i32) -> GPtr<u8> {
        let pool = object_pool();
        let slot = pool.slot(handle >> 8);
        object_pool_create_at_ref(pool.ptr(), handle);
        slot.into()
    }

    /// `CObject::CanBeDeleted`: false for mission, cutscene and decoration objects.
    #[hook(addr = 0x59F120, conv = thiscall, name = "CObject::CanBeDeleted", expect = "0F B6 81 3C 01 00 00", this = "CObject")]
    pub fn can_be_deleted(self) -> u8 {
        u8::from(!matches!(
            self.object_type().read(),
            ObjectType::Mission | ObjectType::Cutscene | ObjectType::Decoration | ObjectType::Mission2
        ))
    }

    /// `CObject::SetIsStatic(bool)`: `bIsStatic`; when cleared on a door whose start angle is below -1000, the
    /// angle becomes the current heading. Always clears `bDoorHitEndStop`.
    #[hook(addr = 0x5A0760, conv = thiscall, name = "CObject::SetIsStatic", expect = "8A 44 24 04 0F B6 D0", this = "CObject")]
    pub fn set_is_static(self, v: u8) {
        let mut f = self.flags().read();
        f.set(EntityFlags::IS_STATIC, v & 1 != 0);
        self.flags().write(f);
        // fcomp -1000; test ah,5; jp: only Less goes on
        if v == 0
            && self.disable_move_force().get() != 0
            && !x(self.door_start_angle().read()).fcom(x(DOOR_ANGLE_UNSET.get())).test_parity(0x05)
        {
            let h = match self.matrix().read() {
                None => x(self.placement().heading().read()),
                Some(m) => matrix_heading(m.into()),
            };
            self.physical_flags().update(|f| f - PhysicalFlags::DOOR_HIT_END_STOP);
            self.door_start_angle().write(h.to_f32());
            return;
        }
        self.physical_flags().update(|f| f - PhysicalFlags::DOOR_HIT_END_STOP);
    }

    /// `CObject::SetupLighting`: scorched objects replace the world lights (0.18) and return true; light objects
    /// activate the directional light and return `CRenderer::SetupLightingForEntity`; else false.
    #[hook(addr = 0x554FA0, conv = thiscall, name = "CObject::SetupLighting", expect = "56 8B F1 F7 46 40 00 00 00 20", this = "CObject")]
    pub fn setup_lighting(self) -> u8 {
        if self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            world_replace_normal_lights_with_scorched(SCENE_WORLD.get(), f32::from_bits(0x3E38_51EC));
            return 1;
        }
        if self.flags().read().contains(EntityFlags::LIGHT_OBJECT) {
            activate_directional();
            return setup_lighting_for_entity(self.into()) as u8;
        }
        0
    }

    /// `CObject::RefModelInfo(int32)`: stores the index and adds a reference to that model info.
    #[hook(addr = 0x59F330, conv = thiscall, name = "CObject::RefModelInfo", expect = "8B 44 24 04 66 89 81 4A 01 00 00", this = "CObject")]
    pub fn ref_model_info(self, idx: i32) {
        self.ref_model_index().write(idx as i16);
        model_info_add_ref(model_infos().at(idx as usize).get().ptr().cast());
    }

    /// `CObject::SetRemapTexture(RwTexture*, int16 txd)`: the whole argument dword is compared with -1
    /// (original) before `CTxdStore::AddRef`.
    #[hook(addr = 0x59F350, conv = thiscall, name = "CObject::SetRemapTexture", expect = "8B 44 24 04 89 81 6C 01 00 00", this = "CObject")]
    pub fn set_remap_texture(self, tex: GPtr<u8>, txd: i32) {
        self.remap_texture().write(tex);
        self.remap_txd().write(txd as i16);
        if txd != -1 {
            txd_store_add_ref(txd);
        }
    }

    #[hook(addr = 0x59F320, conv = thiscall, name = "CObject::CanBeTargetted", expect = "8B 81 40 01 00 00", this = "CObject")]
    pub fn can_be_targetted(self) -> u8 {
        u8::from(self.object_flags().read().contains(ObjectFlags::IS_TARGETABLE))
    }

    #[hook(addr = 0x59F300, conv = thiscall, name = "CObject::SetObjectTargettable", expect = "0F B6 44 24 04", this = "CObject")]
    pub fn set_object_targettable(self, v: u8) {
        let mut f = self.object_flags().read();
        f.set(ObjectFlags::IS_TARGETABLE, v & 1 != 0);
        self.object_flags().write(f);
    }

    /// `CObject::IsObjectPointerValid_NotInWorld(CObject*)`: slot in range and used (no null test).
    #[hook(addr = 0x5A2B90, conv = cdecl, name = "CObject::IsObjectPointerValid_NotInWorld", expect = "8B 4C 24 04 56")]
    pub fn is_object_pointer_valid_not_in_world(p: GPtr<u8>) -> u8 {
        let pool = object_pool();
        let i = pool_index(pool.ptr(), p, OBJECT_SLOT);
        if i < 0 || i >= pool.size().read() {
            return 0;
        }
        u8::from(!pool.is_free(i))
    }

    /// `CObject::IsObjectPointerValid(CObject*)`: slot in range and used, and a big building or in the world
    /// (a collision list).
    #[hook(addr = 0x5A2C20, conv = cdecl, name = "CObject::IsObjectPointerValid", expect = "56 8B 35 9C 44 B7 00")]
    pub fn is_object_pointer_valid(p: GPtr<u8>) -> u8 {
        let pool = object_pool();
        let i = pool_index(pool.ptr(), p, OBJECT_SLOT);
        if i < 0 || i >= pool.size().read() || pool.is_free(i) {
            return 0;
        }
        let object = Object::from(p);
        if object.flags().read().contains(EntityFlags::IS_BIG_BUILDING) {
            return 1;
        }
        u8::from(u32::from_le_bytes(object.collision_list().read()) != 0)
    }

    /// `CObject::SetMatrixForTrainCrossing(CMatrix*, float angle)`: `r = (0,0,1) x right`; forward =
    /// `r * cos + (0*sin, 0*sin, sin)` (x87 order and f32 temporaries kept); up = `right x forward`.
    #[hook(addr = 0x59F200, conv = cdecl, name = "CObject::SetMatrixForTrainCrossing", expect = "83 EC 3C 56 8B 74 24 44")]
    pub fn set_matrix_for_train_crossing(m: GPtr<u8>, angle: f32) {
        let mut up = [0.0f32, 0.0, 1.0];
        let mut r = [0.0f32; 3];
        let mut v = [0.0f32; 3];
        let mut w = [0.0f32; 3];
        let upp = GPtr::from_raw(up.as_mut_ptr()).cast::<u8>();
        let rp = GPtr::from_raw(r.as_mut_ptr()).cast::<u8>();
        let vp = GPtr::from_raw(v.as_mut_ptr()).cast::<u8>();
        let wp = GPtr::from_raw(w.as_mut_ptr()).cast::<u8>();
        cross_product(rp, upp, m);
        let (r, v, w) = (Vector::from(rp), Vector::from(vp), Vector::from(wp));
        let c = x(angle).fcos();
        let rx = x(r.x().read()).fmul(c).to_f32();
        let ry = x(r.y().read()).fmul(c).to_f32();
        let crz = c.fmul_m(r.z().read());
        let s = x(angle).fsin();
        let zs = x(ZERO.get()).fmul(s);
        let zs32 = zs.to_f32();
        let s32 = s.to_f32();
        v.x().write(x(zs32).fadd_m(rx).to_f32());
        v.y().write(zs.fadd_m(ry).to_f32());
        v.z().write(x(s32).fadd(crz).to_f32());
        cross_product(wp, m, vp);
        let m = Matrix::from(m);
        m.up().x().write(w.x().read());
        m.up().y().write(w.y().read());
        m.up().z().write(w.z().read());
        m.forward().x().write(v.x().read());
        m.forward().y().write(v.y().read());
        m.forward().z().write(v.z().read());
    }

    /// `CObject::SetRelatedDummy(CDummyObject*)`: stores it and tail-calls `dummy->RegisterReference`.
    #[hook(addr = 0x59F160, conv = thiscall, name = "CObject::SetRelatedDummy", expect = "8D 81 70 01 00 00", this = "CObject")]
    pub fn set_related_dummy(self, dummy: GPtr<u8>) {
        self.dummy_object().write(Some(DummyObject::from(dummy)));
        super::entity::register_reference(dummy.into(), self.dummy_object().ptr());
    }

    /// `CObject::RemoveLighting(bool reset)`: when set, point lights removed (unless scorched), ambient colours,
    /// directional light off.
    #[hook(addr = 0x553E10, conv = thiscall, name = "CObject::RemoveLighting", expect = "8A 44 24 04 84 C0", this = "CObject")]
    pub fn remove_lighting(self, reset: u8) {
        if reset == 0 {
            return;
        }
        if !self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            remove_lights_affecting_object();
        }
        set_ambient_colours();
        deactivate_directional();
    }

    /// `CObject::TryToExplode`: when the object data causes an explosion and the object has not exploded: marks
    /// it, `Explode()`, true.
    #[hook(addr = 0x59F2D0, conv = thiscall, name = "CObject::TryToExplode", expect = "8B 81 60 01 00 00", this = "CObject")]
    pub fn try_to_explode(self) -> u8 {
        if self.object_info().get().causes_explosion().read() == 0 {
            return 0;
        }
        let f = self.object_flags().read();
        if f.contains(ObjectFlags::IS_EXPLODED) {
            return 0;
        }
        self.object_flags().write(f | ObjectFlags::IS_EXPLODED);
        object_explode(self.into());
        1
    }

    /// `CObject::AddToControlCodeList`: a new double-link node for `this` at the head of
    /// `CWorld::ms_listObjectsWithControlCode`. Returns the node.
    #[hook(addr = 0x59F400, conv = thiscall, name = "CObject::AddToControlCodeList", expect = "56 6A 0C 8B F1", this = "CObject")]
    pub fn add_to_control_code_list(self) -> GPtr<u8> {
        let n = super::entity::double_node_new(0xC);
        if !n.is_null() {
            // the node's item (the double-link list helpers own the node layout)
            Field::<GPtr<u8>>::at(n).write(self.into());
        }
        self.control_code_list().write(n);
        super::entity::link_double_head(OBJECTS_WITH_CONTROL_CODE.ptr().cast(), n);
        n
    }

    /// `CObject::RemoveFromControlCodeList`: unlinks and frees the node, then clears it.
    #[hook(addr = 0x59F450, conv = thiscall, name = "CObject::RemoveFromControlCodeList", expect = "56 8B F1 8B 86 38 01 00 00", this = "CObject")]
    pub fn remove_from_control_code_list(self) {
        let n = self.control_code_list().read();
        if n.is_null() {
            return;
        }
        super::entity::unlink_double(OBJECTS_WITH_CONTROL_CODE.ptr().cast(), n);
        super::entity::double_node_delete(self.control_code_list().read());
        self.control_code_list().write(GPtr::NULL);
    }

    /// The scalar deleting destructor: `~CObject`, then the object pool slot.
    #[hook(addr = 0x5A2BD0, conv = thiscall, name = "CObject::`scalar deleting destructor'", expect = "56 57 8B F9 E8 87 CA FF FF", this = "CObject")]
    pub fn scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        super::entity::scalar_delete(self.into(), flags, OBJECT_POOL, OBJECT_SLOT)
    }

    /// `CObject::GetRopeHeight`: the rope's segment length (ST0).
    #[hook(addr = 0x59F380, conv = thiscall, name = "CObject::GetRopeHeight", expect = "51 E8 7A 6C FB FF", this = "CObject")]
    pub fn get_rope_height(self) -> X87 {
        x(rope_of(self).segment_length().read())
    }

    /// `CObject::SetRopeHeight(float)` (the argument dword copied).
    #[hook(addr = 0x59F3A0, conv = thiscall, name = "CObject::SetRopeHeight", expect = "51 E8 5A 6C FB FF", this = "CObject")]
    pub fn set_rope_height(self, h: u32) {
        rope_of(self).segment_length().write(f32::from_bits(h));
    }

    #[hook(addr = 0x59F3C0, conv = thiscall, name = "CObject::GetObjectCarriedWithRope", expect = "51 E8 3A 6C FB FF", this = "CObject")]
    pub fn get_object_carried_with_rope(self) -> GPtr<u8> {
        rope_of(self).rope_attach_object().read().map_or(GPtr::NULL, Into::into)
    }

    /// `CObject::ReleaseObjectCarriedWithRope`: `CRope::ReleasePickedUpObject` (tail jump).
    #[hook(addr = 0x59F3E0, conv = thiscall, name = "CObject::ReleaseObjectCarriedWithRope", expect = "51 E8 1A 6C FB FF", this = "CObject")]
    pub fn release_object_carried_with_rope(self) {
        rope_release_picked_up_object(rope_of(self).into());
    }

    /// `CObject::LockDoor`: collidable without collision force, door closed, then `ResetDoorAngle` (tail jump).
    #[hook(addr = 0x59F5C0, conv = thiscall, name = "CObject::LockDoor", expect = "8B 51 40 8B 81 40 01 00 00", this = "CObject")]
    pub fn lock_door(self) {
        let f = self.physical_flags().read() | PhysicalFlags::DISABLE_COLLISION_FORCE | PhysicalFlags::COLLIDABLE;
        let o = self.object_flags().read() - ObjectFlags::IS_DOOR_OPEN;
        self.physical_flags().write(f);
        self.object_flags().write(o);
        self.reset_door_angle();
    }

    /// `CObject::CanBeUsedToTakeCoverBehind`: not for mission objects; always for the fire hydrant; not for tag
    /// models; else when the col model height is in (0.75, 1.25) and the matrix up.z > 0.9 (no matrix null test,
    /// original).
    #[hook(addr = 0x5A1B60, conv = thiscall, name = "CObject::CanBeUsedToTakeCoverBehind", expect = "57 8B F9 80 BF 3C 01 00 00 02", this = "CObject")]
    pub fn can_be_used_to_take_cover_behind(self) -> u8 {
        if self.object_type().read() == ObjectType::Mission {
            return 0;
        }
        let model = i32::from(self.model_index().read() as i16);
        if model == i32::from(MI_FIRE_HYDRANT.get()) {
            return 1;
        }
        let info = model_infos().at(model as usize).get();
        if !model_info_as_atomic(info.into()).is_null() {
            let atomic = BaseModelInfo::from(model_info_as_atomic(info.into()));
            if atomic.special_type().get() == SPECIAL_TYPE_TAG {
                return 0;
            }
        }
        let col = ColModel::from(model_infos().at(model as usize).get().col_model().read());
        let h = x(col.bound_box().max().z().read()).fsub_m(col.bound_box().min().z().read());
        // fcom 1.25; test ah,5; jp: only Less goes on
        if h.fcom(x(COVER_MAX_HEIGHT.get())).test_parity(0x05) {
            return 0;
        }
        // fcomp 0.75; test ah,0x41; jne: only Greater goes on
        if h.fcom(x(COVER_MIN_HEIGHT.get())).test_any(0x41) {
            return 0;
        }
        let m = self.matrix().get();
        if x(m.up().z().read()).fcom(x(COVER_MIN_UP_Z.get())).test_any(0x41) {
            return 0;
        }
        1
    }

    /// `CObject::CreateRwObject` (`jmp CEntity::CreateRwObject`; non-HOODLUM jump, expect + 1 byte).
    #[hook(addr = 0x59F110, conv = thiscall, name = "CObject::CreateRwObject", expect = "E9 1B 4C F9 FF 90", this = "CObject")]
    pub fn create_rw_object(self) {
        entity_create_rw_object(self.into());
    }

    /// `CObject::DeleteAllTempObjects`: removes and deletes every temporary object.
    #[hook(addr = 0x5A18B0, conv = cdecl, name = "CObject::DeleteAllTempObjects", expect = "51 55 8B 2D 9C 44 B7 00")]
    pub fn delete_all_temp_objects() {
        for_each_object(|o| {
            if o.object_type().read() == ObjectType::Temporary {
                remove_and_delete(o.into());
            }
        });
    }

    /// `CObject::DeleteAllMissionObjects`: removes and deletes every mission object.
    #[hook(addr = 0x5A1910, conv = cdecl, name = "CObject::DeleteAllMissionObjects", expect = "51 53 8B 1D 9C 44 B7 00")]
    pub fn delete_all_mission_objects() {
        for_each_object(|o| {
            if matches!(o.object_type().read(), ObjectType::Mission | ObjectType::Mission2) {
                remove_and_delete(o.into());
            }
        });
    }

    /// `CObject::DeleteAllTempObjectsInArea(CVector point, float radius)`: temporary objects with
    /// `r^2 > (dz^2 + dy^2) + dx^2`.
    #[hook(addr = 0x5A1980, conv = cdecl, name = "CObject::DeleteAllTempObjectsInArea", expect = "83 EC 10 A1 9C 44 B7 00")]
    pub fn delete_all_temp_objects_in_area(px: f32, py: f32, pz: f32, radius: f32) {
        for_each_object(|o| {
            if o.object_type().read() != ObjectType::Temporary {
                return;
            }
            let p = o.position();
            let dz = x(pz).fsub_m(p.z().read());
            let dy = x(py).fsub_m(p.y().read());
            let dx = x(px).fsub_m(p.x().read());
            let s = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            if !x(radius).fmul_m(radius).fcom(s).test_any(0x41) {
                remove_and_delete(o.into());
            }
        });
    }

    /// `CObject::TryToFreeUpTempObjects(int32 n)`: from the last slot down, removes and deletes up to `n`
    /// temporary objects that are not visible (`CEntity::IsVisible`).
    #[hook(addr = 0x5A1840, conv = cdecl, name = "CObject::TryToFreeUpTempObjects", expect = "51 A1 9C 44 B7 00")]
    pub fn try_to_free_up_temp_objects(n: i32) {
        let pool = object_pool();
        let mut i = pool.size().read();
        if i == 0 {
            return;
        }
        let mut n = n;
        loop {
            i -= 1;
            if n <= 0 {
                return;
            }
            if !pool.is_free(i) {
                let o = pool.slot(i);
                if !o.is_null()
                    && o.object_type().read() == ObjectType::Temporary
                    && super::entity::is_visible(o.into()) == 0
                {
                    remove_and_delete(o.into());
                    n -= 1;
                }
            }
            if i == 0 {
                return;
            }
        }
    }

    /// `CObject::ResetDoorAngle`: for doors whose start angle is not below-or-equal -1000 (NaN included):
    /// heading = start angle, `SetIsStatic(true)` (vtable), move/turn speeds and their friction vectors zero,
    /// RW matrix and frame updated.
    #[hook(addr = 0x59F4B0, conv = thiscall, name = "CObject::ResetDoorAngle", expect = "83 EC 10 56 8B F1", this = "CObject")]
    pub fn reset_door_angle(self) {
        if self.disable_move_force().get() == 0 {
            return;
        }
        // fcomp -1000; test ah,0x41; jnp: Less / Equal leave
        if !x(self.door_start_angle().read()).fcom(x(DOOR_ANGLE_UNSET.get())).test_parity(0x41) {
            return;
        }
        let a = self.door_start_angle().read();
        match self.matrix().read() {
            None => self.placement().heading().write(a),
            Some(m) => super::entity::matrix_set_rotate_z_only(m.into(), a),
        }
        entity_vset_is_static(self.into(), 1);
        for v in [self.move_speed(), self.friction_move_speed(), self.turn_speed(), self.friction_turn_speed()] {
            v.x().write(0.0);
            v.y().write(0.0);
            v.z().write(0.0);
        }
        update_rw_matrix(self.into());
        super::entity::update_rw_frame(self.into());
    }

    /// `CObject::GetLightingFromCollisionBelow`: `CWorld::ProcessVerticalLine(pos, -1000, ..., buildings +
    /// dummies)`; on a hit the col point's lighting becomes the object's.
    #[hook(addr = 0x59FD00, conv = thiscall, name = "CObject::GetLightingFromCollisionBelow", expect = "83 EC 30 56 8B F1", this = "CObject")]
    pub fn get_lighting_from_collision_below(self) {
        let mut cp = [0u32; 11];
        let mut ent = [0u32; 1];
        let cpp = GPtr::from_raw(cp.as_mut_ptr()).cast::<u8>();
        let entp = GPtr::from_raw(ent.as_mut_ptr()).cast::<u8>();
        if world_process_vertical_line(self.position().ptr(), -1000.0, cpp, entp, 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
            self.col_lighting().write(ColPoint::from(cpp).lighting_b().read());
        }
    }

    /// `CObject::CObject()`: `CPhysical` base, the vtable, related dummy null, `Init()`, type 0. Returns `this`.
    /// (The SEH frame around the base constructor is not built: stack only.)
    #[hook(addr = 0x5A1D10, conv = thiscall, name = "CObject", expect = "6A FF 68 A8 D2 83 00", this = "CObject")]
    pub fn constructor(self) -> GPtr<u8> {
        physical_ctor(self.into());
        self.vtable().write(OBJECT_VTABLE);
        self.dummy_object().write(None);
        self.init();
        self.object_type().write(ObjectType::Unclassified);
        self.into()
    }

    /// `CObject::CObject(int32 model, bool create)`: `CPhysical` base, the vtable, related dummy null,
    /// `SetModelIndex` or `SetModelIndexNoCreate`, `Init()`. Returns `this`. (The SEH frame is not built.)
    #[hook(addr = 0x5A1D70, conv = thiscall, name = "CObject", expect = "6A FF 68 C8 D2 83 00", this = "CObject")]
    pub fn constructor_with_model(self, model: u32, create: u8) -> GPtr<u8> {
        physical_ctor(self.into());
        self.vtable().write(OBJECT_VTABLE);
        self.dummy_object().write(None);
        if create != 0 {
            super::entity::set_model_index(self.into(), model);
        } else {
            super::entity::set_model_index_no_create(self.into(), model);
        }
        self.init();
        self.into()
    }

    /// `CObject::CObject(CDummyObject*)`: `CPhysical` base, the vtable, the dummy's model (no create); its
    /// RwObject taken over (`AttachToRwObject(.., true)`) or its matrix copied (`SetMatrix(dummy.GetMatrix())`);
    /// dummy detached; `Init()`; IPL / area bytes and `bRenderDamaged` copied; `bLightObject` when the atomic
    /// has no CBPC pipeline. Returns `this`. (SEH frame not built; the related dummy is not written here,
    /// original.)
    #[hook(addr = 0x5A1DF0, conv = thiscall, name = "CObject", expect = "6A FF 68 E8 D2 83 00", this = "CObject")]
    pub fn constructor_from_dummy(self, dummy: GPtr<u8>) -> GPtr<u8> {
        let d = DummyObject::from(dummy);
        physical_ctor(self.into());
        self.vtable().write(OBJECT_VTABLE);
        super::entity::set_model_index_no_create(self.into(), i32::from(d.model_index().read() as i16) as u32);
        let rw = d.rw_object().read();
        if !rw.is_null() {
            super::entity::attach_to_rw_object(self.into(), rw, 1);
        } else {
            let m = super::entity::get_matrix(dummy.into());
            placeable_set_matrix(self.into(), m);
        }
        super::entity::detach_from_rw_object(dummy.into());
        self.init();
        self.ipl_index().write(d.ipl_index().read());
        self.area_code().write(d.area_code().read());
        let rw = self.rw_object().read();
        let mut t = self.flags().read();
        t.set(EntityFlags::RENDER_DAMAGED, d.flags().read().contains(EntityFlags::RENDER_DAMAGED));
        self.flags().write(t);
        if !rw.is_null() {
            // the RwObject's type byte (RenderWare's): 1 is an atomic
            let a = if sa_core::field::rd::<u8>(rw, 0) == 1 { rw } else { super::entity::rw_get_first_atomic(rw) };
            if is_cbpc_pipeline_attached(a) == 0 {
                self.flags().update(|f| f | EntityFlags::LIGHT_OBJECT);
            }
        }
        self.into()
    }

    /// `CObject::Create(CDummyObject*)`: a pool slot (the pool locked around the first try) constructed from
    /// the dummy; when full, frees up 5 temporary objects and 5 water creatures and tries once more. Null on
    /// failure. (The SEH frame is not built.)
    #[hook(addr = 0x5A2070, conv = cdecl, name = "CObject::Create-dummy", expect = "6A FF 68 46 D3 83 00", this = "CObject")]
    pub fn create_from_dummy(dummy: GPtr<u8>) -> GPtr<u8> {
        object_pool().is_locked().write(1);
        let p = object_pool_new(object_pool_ptr());
        let o = if p.is_null() { GPtr::NULL } else { Object::from(p).constructor_from_dummy(dummy) };
        object_pool().is_locked().write(0);
        if !o.is_null() {
            return o;
        }
        Object::try_to_free_up_temp_objects(5);
        water_creatures_try_to_free_up(WATER_CREATURE_MANAGER.ptr().cast(), 5);
        let p = object_pool_new(object_pool_ptr());
        if p.is_null() {
            return GPtr::NULL;
        }
        Object::from(p).constructor_from_dummy(dummy)
    }

    /// `CObject::Create(int32 model, bool)` (the bool is not used): a pool slot (the pool locked around the
    /// first try) constructed without RwObject; when full, frees up 5 temporary objects and 5 water creatures
    /// and tries once more. Null on failure. (SEH frame not built.)
    #[hook(addr = 0x5A1F60, conv = cdecl, name = "CObject::Create-intbool", expect = "6A FF 68 26 D3 83 00")]
    pub fn create_from_model(model: u32, _create: u8) -> GPtr<u8> {
        object_pool().is_locked().write(1);
        let p = object_pool_new(object_pool_ptr());
        let o = if p.is_null() { GPtr::NULL } else { construct_inline(Object::from(p), model) };
        object_pool().is_locked().write(0);
        if !o.is_null() {
            return o;
        }
        Object::try_to_free_up_temp_objects(5);
        water_creatures_try_to_free_up(WATER_CREATURE_MANAGER.ptr().cast(), 5);
        let p = object_pool_new(object_pool_ptr());
        if p.is_null() {
            return GPtr::NULL;
        }
        construct_inline(Object::from(p), model)
    }

    /// `CObject::GrabObjectToCarryWithRope(CPhysical*)`: the rope of `this` releases its load, takes `obj`
    /// (registered reference), and its attached entity is moved to `obj.matrix * (0, 0, FindPickupHeight(obj))`
    /// (x87 loads before the stores) and loses `bUsesCollision`.
    #[hook(addr = 0x5A1AB0, conv = thiscall, name = "CObject::GrabObjectToCarryWithRope", expect = "83 EC 18 53 56 57", this = "CObject")]
    pub fn grab_object_to_carry_with_rope(self, obj: GPtr<u8>) {
        let rope = rope_of(self);
        rope_release_picked_up_object(rope.into());
        rope.rope_attach_object().write(Some(Entity::from(obj)));
        super::entity::register_reference(obj.into(), rope.rope_attach_object().ptr());
        let h = X87::from_f64_exact(ropes_find_pickup_height(obj)).to_f32();
        let mut v = [0u32, 0, h.to_bits()];
        let mut r = [0u32; 3];
        let carried = rope.rope_attach_object().get().matrix().read().map_or(GPtr::NULL, Into::into);
        let res = Vector::from(super::entity::matrix_mul_vec(
            GPtr::from_raw(r.as_mut_ptr()).cast(),
            carried,
            GPtr::from_raw(v.as_mut_ptr()).cast(),
        ));
        let z = x(res.z().read());
        let y = x(res.y().read());
        let xx = x(res.x().read());
        let d = rope.attached_entity().get().position();
        d.x().write(xx.to_f32());
        d.y().write(y.to_f32());
        d.z().write(z.to_f32());
        rope.attached_entity().get().flags().update(|f| f - EntityFlags::USES_COLLISION);
    }

    /// `CObject::Save()`: a `CObjectSaveStructure` (0x30) written after its size. True.
    #[hook(addr = 0x5D2830, conv = thiscall, name = "CObject::Save", expect = "83 EC 34 51 8D 4C 24 08", this = "CObject")]
    pub fn save(self) -> u8 {
        let mut size = [0x30u32];
        let mut s = [0u32; 0xC];
        let sp = GPtr::from_raw(s.as_mut_ptr()).cast::<u8>();
        save_structure_construct(sp, self.into());
        super::common::save_data_to_work_buffer(GPtr::from_raw(size.as_mut_ptr()).cast(), 4);
        super::common::save_data_to_work_buffer(sp, 0x30);
        1
    }

    /// `CObject::Load()`: the size and the `CObjectSaveStructure`, then `Extract(this)`. True.
    #[hook(addr = 0x5D2870, conv = thiscall, name = "CObject::Load", expect = "83 EC 34 56 8D 44 24 04", this = "CObject")]
    pub fn load(self) -> u8 {
        let mut size = [0u32];
        let mut s = [0u32; 0xC];
        let sp = GPtr::from_raw(s.as_mut_ptr()).cast::<u8>();
        super::common::load_data_from_work_buffer(GPtr::from_raw(size.as_mut_ptr()).cast(), 4);
        super::common::load_data_from_work_buffer(sp, 0x30);
        save_structure_extract(sp, self.into());
        1
    }

    /// `CObject::Teleport(CVector pos, bool)`: out of the world, new position (dword copies), RW matrix and
    /// frame updated, back into the world.
    #[hook(addr = 0x5A17B0, conv = thiscall, name = "CObject::Teleport", expect = "56 8B F1 56 E8 C7 1A FC FF", this = "CObject")]
    pub fn teleport(self, px: u32, py: u32, pz: u32, _reset: u32) {
        world_remove(self.into());
        let d = self.position();
        d.x().write(f32::from_bits(px));
        d.y().write(f32::from_bits(py));
        d.z().write(f32::from_bits(pz));
        update_rw_matrix(self.into());
        super::entity::update_rw_frame(self.into());
        world_add(self.into());
    }

    /// `CObject::Init`: an object entity, the default object data, `SetIsStatic(true)` (vtable), the object
    /// flags (some kept, then attachable to magnets), the model's object data (a col store reference for col
    /// models with collision volumes; a low centre of mass for special types 1 / 2 that have collision force),
    /// door col data reset, the defaults, the model-specific flags and the control-code list.
    #[hook(addr = 0x59F840, conv = thiscall, name = "CObject::Init", expect = "53 56 8B F1 8A 46 36", this = "CObject")]
    pub fn init(self) {
        self.info().kind().set(ENTITY_TYPE_OBJECT);
        self.object_info().write(Some(ObjectData::from(OBJECT_INFOS.ptr())));
        self.col_damage_effect().write(0);
        self.special_col_response_case().write(0);
        self.object_type().write(ObjectType::Game);
        entity_vset_is_static(self.into(), 1);
        let f = (self.object_flags().read() & KEPT_ON_INIT) | ObjectFlags::CAN_BE_ATTACHED_TO_MAGNET;
        let model = self.model_index().read() as i16;
        if model == -1 {
            self.object_flags().write(f - ObjectFlags::HAS_NO_MODEL);
        } else {
            self.object_flags().write(f);
            ObjectData::set_object_data(i32::from(model), self.into());
            let m = i32::from(self.model_index().read() as i16);
            let col = ColModel::from(model_infos().at(m as usize).get().col_model().read());
            if col.flags().read().contains(ColModelFlags::HAS_COLLISION_VOLUMES) {
                col_store_add_ref(i32::from(col.col_slot().read()));
                self.object_flags().update(|f| f | ObjectFlags::HAS_NO_MODEL);
            }
            let m = i32::from(self.model_index().read() as i16);
            let a = model_info_as_atomic(model_infos().at(m as usize).get().into());
            if !a.is_null() {
                let t = BaseModelInfo::from(a).special_type().get();
                if (t == SPECIAL_TYPE_GLASS_TYPE_1 || t == SPECIAL_TYPE_GLASS_TYPE_2)
                    && self.disable_collision_force().get() == 0
                {
                    let b = col.bound_box();
                    let v = x(b.max().z().read())
                        .fsub_m(b.min().z().read())
                        .fmul_m(LOW_CENTRE_OF_MASS_SCALE.get())
                        .fadd_m(b.min().z().read());
                    self.centre_of_mass().z().write(v.to_f32());
                }
            }
        }
        if self.disable_move_force().get() != 0 {
            let col = ColModel::from(super::entity::col_model_of(self.into()));
            if let Some(d) = col.col_data().read() {
                d.num_spheres().write(0);
            }
        }
        let model = self.model_index().read() as i16;
        self.health().write(1000.0);
        self.door_start_angle().write(-1001.0);
        self.removal_time().write(0);
        self.bonus_value().write(0);
        self.cost_value().write(0);
        let car_color = <Array<Field<u8>, 4> as Place>::at(self.car_color().ptr());
        car_color.at(1).write(0);
        car_color.at(0).write(0);
        self.ref_model_index().write(-1);
        self.garage_door_garage_index().write(-1);
        self.last_weapon_damage().write(0xFF);
        self.fire().write(GPtr::NULL);
        let m = i32::from(model);
        if m == i32::from(MI_BUOY.get()) {
            self.physical_flags().update(|f| f | PhysicalFlags::TOUCHING_WATER);
        }
        if model != -1 && super::entity::model_info_get_type(model_infos().at(m as usize).get().into()) == MODEL_INFO_TYPE_TIME {
            self.flags().update(|f| f | EntityFlags::LIGHT_OBJECT);
        }
        let model = self.model_index().read() as i16;
        let m = i32::from(model);
        let is = |mi: &ModelIndex| m == i32::from(mi.get());
        let lamp_post = LAMP_POST_MODELS.iter().any(is)
            || (model != -1 && {
                let info = model_infos().at(m as usize).get();
                !model_info_as_atomic(info.into()).is_null() && {
                    let info = model_infos().at(self.model_index().read() as i16 as usize).get();
                    model_info_sways_in_wind(model_info_as_atomic(info.into())) != 0
                }
            });
        let f = if lamp_post {
            self.object_flags().read() | ObjectFlags::IS_LAMP_POST
        } else {
            self.object_flags().read() - ObjectFlags::IS_LAMP_POST
        };
        let pf = self.physical_flags().read() - PhysicalFlags::ATTACHED_TO_ENTITY;
        self.object_flags().write(f);
        self.object_flags().write(f - ObjectFlags::IS_TARGETABLE);
        self.area_code().write(0xD);
        self.remap_txd().write(-1);
        self.remap_texture().write(GPtr::NULL);
        self.physical_flags().write(pf);
        self.control_code_list().write(GPtr::NULL);
        let m = i32::from(self.model_index().read() as i16);
        let is = |mi: &ModelIndex| m == i32::from(mi.get());
        if CONTROL_CODE_MODELS.iter().any(is) || garages_is_model_index_a_door(m) != 0 {
            self.add_to_control_code_list();
        }
        self.burn_time().write(0);
        self.scale().write(1.0);
        self.col_lighting().write([0x48]);
        self.streamed_script_brain_to_load().write(-1);
    }

    /// `CObject::~CObject()` (catalogue name `CObject`, `FUN_0059f660`): the vtable. A script-brain object:
    /// `SetMissionDoesntRequireModel(streamed script model of its brain)`, the brain bits cleared (re-read after
    /// the call), `RemoveFromWaitingForScriptBrainArray`, no brain. A col store reference released. The radar
    /// blip of its pool handle cleared; the ref model's and the remap txd's references released; a temporary
    /// object leaves the count; off the control-code list. Train crossing 1 relights the path links in a square
    /// of half extent 12 around its related dummy (x87 `fadd`/`fsub`, stored as f32):
    /// `ThePaths.SetLinksBridgeLights(x - h, x + h, y - h, y + h, false)`. A fire is extinguished. Then
    /// `CPhysical::~CPhysical()`, whose EAX is returned.
    #[hook(addr = 0x59f660, conv = thiscall, name = "CObject", expect = "6A FF 68 28 D2 83 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "the CObject destructor: releases model/txd/col refs, frees the physical's lists")]
    pub fn destructor(self) -> u32 {
        self.vtable().write(OBJECT_VTABLE);
        if self.script_brain_status().get() != 0 {
            let b = i32::from(self.streamed_script_brain_to_load().read());
            let brain = SCRIPTS_FOR_BRAINS.ptr().byte_add((b as u32).wrapping_mul(0x14) as i32 as isize);
            // the brain's streamed script index (`CScriptsForBrains` is sa-script's)
            let script = Field::<i16>::at(brain.cast()).read();
            set_mission_doesnt_require_model(i32::from(script) + STREAMED_SCRIPT_MODEL_BASE);
            let f = self.object_flags().read() - SCRIPT_BRAIN_BITS;
            let i = u32::from(self.streamed_script_brain_to_load().read() as u16);
            self.object_flags().write(f);
            remove_from_waiting_for_script_brain_array(self.into(), i);
            self.streamed_script_brain_to_load().write(-1);
        }
        if self.has_no_model().get() != 0 {
            let info = model_infos().at(self.model_index().read() as i16 as usize).get();
            let col = ColModel::from(info.col_model().read());
            col_store_remove_ref(i32::from(col.col_slot().read()));
        }
        let pool = object_pool();
        let i = pool_index(pool.ptr(), self.into(), OBJECT_SLOT);
        let h = i32::from(pool.flags(i)).wrapping_add(i << 8);
        radar_clear_blip_for_entity(3, h);
        let r = self.ref_model_index().read();
        if r != -1 {
            model_info_remove_ref(model_infos().at(r as usize).get().ptr().cast());
        }
        let t = self.remap_txd().read();
        if t != -1 {
            txd_store_remove_ref(i32::from(t));
        }
        if self.object_type().read() == ObjectType::Temporary && NO_TEMP_OBJECTS.get() > 0 {
            NO_TEMP_OBJECTS.set(NO_TEMP_OBJECTS.get() - 1);
        }
        self.remove_from_control_code_list();
        if i32::from(self.model_index().read() as i16) == i32::from(MI_TRAINCROSSING1.get()) {
            let p = self.dummy_object().get().position();
            let (px, py) = (p.x().read(), p.y().read());
            let y1 = x(py).fadd_m(TRAIN_CROSSING_LIGHTS_RANGE.get()).to_f32();
            let y0 = x(py).fsub_m(TRAIN_CROSSING_LIGHTS_RANGE.get()).to_f32();
            let x1 = x(px).fadd_m(TRAIN_CROSSING_LIGHTS_RANGE.get()).to_f32();
            let x0 = x(px).fsub_m(TRAIN_CROSSING_LIGHTS_RANGE.get()).to_f32();
            path_set_links_bridge_lights(GPtr::from_addr(THE_PATHS as usize), x0, x1, y0, y1, 0);
        }
        let fire = self.fire().read();
        if !fire.is_null() {
            fire_extinguish(fire);
        }
        physical_destructor(self.into())
    }
}

#[hook]
impl ObjectData {
    /// `CObjectData::SetObjectData(int32 modelIndex, CObject& obj)`: the object data of the model (the default,
    /// immovable with mass 99999, for none) and the physical flags that follow from it (fstp copies, original
    /// order).
    #[hook(addr = 0x5A2D00, conv = cdecl, name = "CObjectData::SetObjectData", expect = "53 56 8B 74 24 0C")]
    pub fn set_object_data(model: i32, obj: GPtr<u8>) {
        let obj = Object::from(obj);
        let idx = model_infos().at(model as usize).get().object_info_index().read();
        if idx == -1 {
            obj.mass().write(99999.0);
            obj.turn_mass().write(99999.0);
            let f = (obj.physical_flags().read() - PhysicalFlags::APPLY_GRAVITY)
                | PhysicalFlags::DISABLE_COLLISION_FORCE
                | PhysicalFlags::COLLIDABLE
                | PhysicalFlags::EXPLOSION_PROOF;
            obj.object_info().write(Some(ObjectData::from(OBJECT_INFOS.ptr())));
            obj.physical_flags().write(f);
            return;
        }
        let d = ObjectData::from(OBJECT_INFOS.ptr()).offset(isize::from(idx));
        obj.object_info().write(Some(d));
        obj.mass().write(d.mass().read());
        obj.turn_mass().write(x(d.turn_mass().read()).to_f32());
        obj.air_resistance().write(x(d.air_resistance().read()).to_f32());
        obj.elasticity().write(x(d.elasticity().read()).to_f32());
        obj.buoyancy_constant().write(x(d.buoyancy_constant().read()).to_f32());
        obj.col_damage_effect().write(d.col_damage_effect().read());
        // fcomp 99998; test ah,1; jne: Less / NaN skip
        if !x(d.mass().read()).fcom(x(IMMOVABLE_MASS.get())).test_any(0x01) {
            let f = (obj.physical_flags().read() - PhysicalFlags::APPLY_GRAVITY)
                | PhysicalFlags::DISABLE_COLLISION_FORCE
                | PhysicalFlags::COLLIDABLE;
            obj.physical_flags().write(f);
            if d.col_damage_effect().read() == 0 {
                obj.physical_flags().write(f | PhysicalFlags::EXPLOSION_PROOF);
            }
        }
        match d.special_col_response_case().read() {
            COL_RESPONSE_SWINGING_DOOR => {
                let f = obj.physical_flags().read() | PhysicalFlags::DISABLE_MOVE_FORCE;
                let o = obj.object_flags().read() - ObjectFlags::IS_DOOR_MOVING - ObjectFlags::IS_DOOR_OPEN;
                obj.physical_flags().write(f);
                obj.object_flags().write(o);
            }
            COL_RESPONSE_SLIDING_DOOR => {
                let o = (obj.object_flags().read() - ObjectFlags::IS_DOOR_OPEN) | ObjectFlags::IS_DOOR_MOVING;
                let f = obj.physical_flags().read()
                    | PhysicalFlags::DISABLE_COLLISION_FORCE
                    | PhysicalFlags::COLLIDABLE
                    | PhysicalFlags::DISABLE_MOVE_FORCE;
                obj.physical_flags().write(f);
                obj.object_flags().write(o);
            }
            COL_RESPONSE_SWINGING => {
                obj.physical_flags().update(|f| f | PhysicalFlags::INFINITE_MASS);
                let col = ColModel::from(model_infos().at(model as usize).get().col_model().read());
                let z = x(col.bound_box().min().z().read()).fmul_m(SWINGING_CENTRE_OF_MASS_SCALE.get()).to_f32();
                object_set_centre_of_mass(obj.into(), 0.0, 0.0, z);
            }
            COL_RESPONSE_INFINITE_MASS_NO_GRAVITY => {
                obj.physical_flags().update(|f| (f - PhysicalFlags::APPLY_GRAVITY) | PhysicalFlags::DISABLE_Z);
            }
            _ => {}
        }
    }
}

#[hook]
impl CutsceneObject {
    /// `CCutsceneObject::SetupLighting`: `ActivateDirectional()` then `CRenderer::SetupLightingForEntity(this)`.
    #[hook(addr = 0x553F40, conv = thiscall, name = "CCutsceneObject::SetupLighting", expect = "56 8B F1 E8 38 1D 1E 00", this = "CCutsceneObject")]
    pub fn setup_lighting(self) -> u8 {
        activate_directional();
        setup_lighting_for_entity(self.into()) as u8
    }

    /// `CCutsceneObject::RemoveLighting(bool)` (the argument is not tested): point lights removed (unless
    /// scorched), ambient colours, directional light off.
    #[hook(addr = 0x5533F0, conv = thiscall, name = "CCutsceneObject::RemoveLighting", expect = "F7 41 40 00 00 00 20", this = "CCutsceneObject")]
    pub fn remove_lighting(self, _reset: u8) {
        if !self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            remove_lights_affecting_object();
        }
        set_ambient_colours();
        deactivate_directional();
    }

    /// `CCutsceneObject::SetupCarPipeAtomicsForClump(uint32 model, RpClump*)`: the keys of the six car model
    /// names are computed once; a clump of one of those models gets the car pipe on every atomic.
    #[hook(addr = 0x5B1AB0, conv = cdecl, name = "CCutsceneObject::SetupCarPipeAtomicsForClump", expect = "A0 58 40 BC 00", this = "CCutsceneObject")]
    pub fn setup_car_pipe_atomics_for_clump(model: u32, clump: GPtr<u8>) {
        let names = CAR_PIPE_MODEL_NAMES.place::<Array<Field<u32>, 6>>();
        let keys = CAR_PIPE_MODEL_KEYS.place::<Array<Field<u32>, 6>>();
        if CAR_PIPE_MODEL_KEYS_DONE.get() == 0 {
            CAR_PIPE_MODEL_KEYS_DONE.set(1);
            for i in 0..6usize {
                let k = key_gen_get_uppercase_key(GPtr::from_addr(names.at(i).read() as usize));
                keys.at(i).write(k);
            }
        }
        let key = model_infos().at(model as i32 as usize).get().key().read();
        for i in 0..6usize {
            if keys.at(i).read() == key {
                super::entity::rp_clump_for_all_atomics(clump, SET_CAR_PIPE_CB, 0);
                return;
            }
        }
    }

    /// `CCutsceneObject::SetModelIndex(uint32)`: `CEntity::SetModelIndex`; clumps get their anim blend data
    /// (velocity pointer = the move speed, first frame flag 0x10) and the car pipe; the model's alpha becomes 0xFF.
    #[hook(addr = 0x5B1B20, conv = thiscall, name = "CCutsceneObject::SetModelIndex", expect = "56 57 8B 7C 24 0C", this = "CCutsceneObject")]
    pub fn set_model_index(self, model: u32) {
        use sa_core::field::{rd, wr};
        super::entity::set_model_index(self.into(), model);
        let rw = self.rw_object().read();
        // the RwObject's type byte (RenderWare's): 2 is a clump
        if rd::<u8>(rw, 0) == 2 {
            rp_anim_blend_clump_init(rw);
            // the clump's anim blend data (`CAnimBlendClumpData` is sa-anim's): +0xC the velocity pointer,
            // +0x10 the frames, whose first flag byte gets 0x10
            let off = ANIM_BLEND_CLUMP_OFFSET.get();
            let data = rd::<GPtr<u8>>(self.rw_object().read(), off as isize);
            wr::<GPtr<u8>>(data, 0xC, self.move_speed().ptr());
            let data = rd::<GPtr<u8>>(self.rw_object().read(), ANIM_BLEND_CLUMP_OFFSET.get() as isize);
            let fr = rd::<GPtr<u8>>(data, 0x10);
            wr::<u8>(fr, 0, rd::<u8>(fr, 0) | 0x10);
            CutsceneObject::setup_car_pipe_atomics_for_clump(model, self.rw_object().read());
        }
        model_infos().at(model as i32 as usize).get().alpha().write(0xFF);
    }
}

#[hook]
impl HandObject {
    /// `CHandObject::~CHandObject` (`jmp ~CObject`; non-HOODLUM jump, expect + 1 byte).
    #[hook(addr = 0x59F000, conv = thiscall, name = "thunk_FUN_0059f660", expect = "E9 5B 06 00 00 90", this = "CHandObject")]
    pub fn destructor(self) {
        let object: Object = *self;
        object.destructor();
    }

    #[hook(addr = 0x59EFE0, conv = thiscall, name = "CHandObject::`scalar deleting destructor'", expect = "56 8B F1 E8 18 00 00 00", this = "CHandObject")]
    pub fn scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            Object::operator_delete(self.into());
        }
        self.into()
    }

    /// `CHandObject::ProcessControl`: the matrix follows the ped's bone matrix of its skin hierarchy (a
    /// temporary `CMatrix` attached to it, assigned); then `bIsInSafePosition` and `CPhysical::RemoveAndAdd`.
    /// (SEH frame not built.)
    #[hook(addr = 0x59EC40, conv = thiscall, name = "CHandObject::ProcessControl", expect = "6A FF 68 C8 D1 83 00", this = "CHandObject")]
    pub fn process_control(self) {
        let ped = self.ped().get();
        let h = super::entity::rw_get_anim_hierarchy_from_skin_clump(ped.rw_object().read());
        let mats = rp_h_anim_hierarchy_get_matrix_array(h);
        let bone = mats.byte_add((self.bone_index().read() << 6) as i32 as isize);
        let mut tmp = [0u32; 0x12];
        let tp = GPtr::from_raw(tmp.as_mut_ptr()).cast::<u8>();
        super::entity::matrix_ctor_attach(tp, bone, 0);
        matrix_assign(self.matrix().read().map_or(GPtr::NULL, Into::into), tp);
        super::entity::matrix_dtor(tp);
        self.flags().update(|f| f | EntityFlags::IS_IN_SAFE_POSITION);
        physical_remove_and_add(self.into());
    }
}

#[hook]
impl DummyObject {
    /// `CDummyObject::~CDummyObject`: the vtable, then `CDummy::~CDummy`.
    #[hook(addr = 0x59EAB0, conv = thiscall, name = "CDummyObject::~CDummyObject", expect = "C7 01 78 6E 86 00", this = "CDummyObject")]
    pub fn destructor(self) {
        self.vtable().write(DUMMY_OBJECT_VTABLE);
        super::entity::dummy_dtor(self.into());
    }

    #[hook(addr = 0x59EB50, conv = thiscall, name = "CDummyObject::`scalar deleting destructor'", expect = "56 8B F1 E8 58 FF FF FF", this = "CDummyObject")]
    pub fn scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            super::entity::dummy_delete(self.into());
        }
        self.into()
    }

    /// `CDummyObject::CDummyObject(CObject*)`: `CDummy` base, the vtable, the object's model (no create), its
    /// RwObject taken over (`AttachToRwObject(.., true)`) and detached from it, IPL / area bytes copied,
    /// `CIplStore::IncludeEntity(ipl, this)`. Returns `this`. (The SEH frame is not built.)
    #[hook(addr = 0x59EA20, conv = thiscall, name = "CDummyObject::CDummyObject", expect = "6A FF 68 A8 D1 83 00", this = "CDummyObject")]
    pub fn constructor(self, obj: GPtr<u8>) -> GPtr<u8> {
        let object = Object::from(obj);
        super::entity::dummy_ctor(self.into());
        self.vtable().write(DUMMY_OBJECT_VTABLE);
        super::entity::set_model_index_no_create(self.into(), i32::from(object.model_index().read() as i16) as u32);
        let rw = object.rw_object().read();
        if !rw.is_null() {
            super::entity::attach_to_rw_object(self.into(), rw, 1);
        }
        super::entity::detach_from_rw_object(obj.into());
        let ipl = object.ipl_index().read();
        self.ipl_index().write(ipl);
        self.area_code().write(object.area_code().read());
        ipl_store_include_entity(i32::from(ipl), self.into());
        self.into()
    }

    /// `CDummyObject::UpdateFromObject(CObject*)`: takes over the object's RwObject (`bUsesCollision |
    /// bIsVisible`), detaches it from the object; for objects of an IPL whose entry has dynamic streaming
    /// disabled, copies `bRenderDamaged`, `bIsVisible` and `bUsesCollision`; moves the LOD index.
    #[hook(addr = 0x59EB70, conv = thiscall, name = "CDummyObject::UpdateFromObject", expect = "56 8B F1 8B 4E 1C", this = "CDummyObject")]
    pub fn update_from_object(self, obj: GPtr<u8>) {
        let object = Object::from(obj);
        self.flags().update(|f| f | EntityFlags::USES_COLLISION | EntityFlags::IS_VISIBLE);
        object.flags().update(|f| f | EntityFlags::IM_BEING_RENDERED);
        entity_attach_to_rw_object(self.into(), object.rw_object().read(), 0);
        object.flags().update(|f| f - EntityFlags::IM_BEING_RENDERED);
        update_rw_matrix(self.into());
        super::entity::detach_from_rw_object(obj.into());
        let ipl = object.ipl_index().read();
        if ipl != 0 {
            let pool = sa_core::pool::Pool::<IplDef, 0x34>::at(IPL_POOL.get());
            let def = if pool.is_free(i32::from(ipl)) { IplDef::from(GPtr::<u8>::NULL) } else { pool.slot(i32::from(ipl)) };
            if def.disable_dynamic_streaming().read() {
                let mut t = self.flags().read();
                for bit in [EntityFlags::RENDER_DAMAGED, EntityFlags::IS_VISIBLE, EntityFlags::USES_COLLISION] {
                    t.set(bit, object.flags().read().contains(bit));
                    self.flags().write(t);
                }
            }
        }
        self.lod_index().write(object.lod_index().read());
        object.lod_index().write(0);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_OBJECT_DESTRUCTOR,
    HOOK_OBJECT_OPERATOR_NEW,
    HOOK_OBJECT_OPERATOR_DELETE,
    HOOK_OBJECT_CAN_BE_DELETED,
    HOOK_OBJECT_SET_IS_STATIC,
    HOOK_OBJECT_SETUP_LIGHTING,
    HOOK_CUTSCENE_OBJECT_SETUP_LIGHTING,
    HOOK_OBJECT_REF_MODEL_INFO,
    HOOK_OBJECT_SET_REMAP_TEXTURE,
    HOOK_OBJECT_CAN_BE_TARGETTED,
    HOOK_OBJECT_SET_OBJECT_TARGETTABLE,
    HOOK_OBJECT_IS_OBJECT_POINTER_VALID_NOT_IN_WORLD,
    HOOK_OBJECT_IS_OBJECT_POINTER_VALID,
    HOOK_OBJECT_SET_MATRIX_FOR_TRAIN_CROSSING,
    HOOK_OBJECT_SET_RELATED_DUMMY,
    HOOK_OBJECT_REMOVE_LIGHTING,
    HOOK_CUTSCENE_OBJECT_REMOVE_LIGHTING,
    HOOK_OBJECT_TRY_TO_EXPLODE,
    HOOK_OBJECT_ADD_TO_CONTROL_CODE_LIST,
    HOOK_OBJECT_REMOVE_FROM_CONTROL_CODE_LIST,
    HOOK_OBJECT_SCALAR_DELETING_DESTRUCTOR,
    HOOK_HAND_OBJECT_DESTRUCTOR,
    HOOK_HAND_OBJECT_SCALAR_DELETING_DESTRUCTOR,
    HOOK_DUMMY_OBJECT_DESTRUCTOR,
    HOOK_DUMMY_OBJECT_SCALAR_DELETING_DESTRUCTOR,
    HOOK_OBJECT_GET_ROPE_HEIGHT,
    HOOK_OBJECT_SET_ROPE_HEIGHT,
    HOOK_OBJECT_GET_OBJECT_CARRIED_WITH_ROPE,
    HOOK_OBJECT_RELEASE_OBJECT_CARRIED_WITH_ROPE,
    HOOK_OBJECT_LOCK_DOOR,
    HOOK_OBJECT_OPERATOR_NEW_AT,
    HOOK_OBJECT_CAN_BE_USED_TO_TAKE_COVER_BEHIND,
    HOOK_OBJECT_CREATE_RW_OBJECT,
    HOOK_OBJECT_DELETE_ALL_TEMP_OBJECTS,
    HOOK_OBJECT_DELETE_ALL_MISSION_OBJECTS,
    HOOK_OBJECT_DELETE_ALL_TEMP_OBJECTS_IN_AREA,
    HOOK_OBJECT_TRY_TO_FREE_UP_TEMP_OBJECTS,
    HOOK_OBJECT_RESET_DOOR_ANGLE,
    HOOK_OBJECT_GET_LIGHTING_FROM_COLLISION_BELOW,
    HOOK_OBJECT_CONSTRUCTOR,
    HOOK_OBJECT_DATA_SET_OBJECT_DATA,
    HOOK_OBJECT_SAVE,
    HOOK_OBJECT_LOAD,
    HOOK_OBJECT_TELEPORT,
    HOOK_DUMMY_OBJECT_UPDATE_FROM_OBJECT,
    HOOK_OBJECT_CONSTRUCTOR_WITH_MODEL,
    HOOK_OBJECT_CREATE_FROM_DUMMY,
    HOOK_OBJECT_GRAB_OBJECT_TO_CARRY_WITH_ROPE,
    HOOK_DUMMY_OBJECT_CONSTRUCTOR,
    HOOK_CUTSCENE_OBJECT_SETUP_CAR_PIPE_ATOMICS_FOR_CLUMP,
    HOOK_CUTSCENE_OBJECT_SET_MODEL_INDEX,
    HOOK_OBJECT_CREATE_FROM_MODEL,
    HOOK_OBJECT_INIT,
    HOOK_OBJECT_CONSTRUCTOR_FROM_DUMMY,
    HOOK_HAND_OBJECT_PROCESS_CONTROL,
];
