//! `CPickup` / `CPickups` leaves (PORT-WORLD). Ported from the 1.0 US bytes (gta-reversed
//! `Pickup.cpp`, `Pickups.cpp` and `docs/re/specs/WORLD/CPickup*.md` as reading aids).
//!
//! A pickup's position is stored in eighths of a unit (int16 per component); a handle is
//! `(reference << 16) | index`.

use sa_anim::cutscene::{CUTSCENE_LOAD_STATUS, CUTSCENE_RUNNING};
use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::timer::{FRAME_COUNTER, TIME_MS};
use sa_core::view::{Array, Field, Value, View};
use sa_core::views::{EntityFlags, PhysicalFlags, Vector};
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_stream::modelinfo::model_indices::{
    MI_OYSTER, MI_PICKUP_2P_KILLFRENZY, MI_PICKUP_ADRENALINE, MI_PICKUP_BODYARMOUR, MI_PICKUP_BONUS, MI_PICKUP_CLOTHES,
    MI_PICKUP_HEALTH, MI_PICKUP_KILLFRENZY,
};
use sa_stream::shared::model_infos;
use sa_stream::views::WeaponModelInfo;

use super::common::{
    find_player_ped, find_player_vehicle, ftol32, x, xi, AUDIO_ENGINE, CAMERA_MIRROR_ACTIVE, CAMERA_MIRROR_VIEW_MATRIX,
    CAMERA_VIEW_MATRIX, CAMERA_WIDE_SCREEN_ON, THE_CAMERA,
};
use super::cworld::{player_money, player_ped, PLAYER_IN_FOCUS};
use super::replay_playback::{MODE_PLAYBACK, REPLAY_MODE};
use crate::views::{Object, ObjectFlags, ObjectType, Pickup, PickupFlags, PickupType};

pub const NUM_PICKUPS: usize = 620;
pub const PICKUP_SIZE: usize = 0x20;
pub const NUM_COLLECTED: usize = 20;

const _: () = assert!(PICKUP_SIZE == sa_core::layouts::size::CPickup);

sa_core::globals! {
    list GLOBALS;
    /// `CPickups::DisplayHelpMessage`
    pub static DISPLAY_HELP_MESSAGE @ 0x8A5F48: u8 = 10;
    /// `CPickups::CollectedPickUpIndex`
    pub static COLLECTED_PICKUP_INDEX @ 0x978624: u16 = 0;
    /// `CPickups::aPickUpsCollected`
    pub static PICKUPS_COLLECTED @ 0x978628: [i32; NUM_COLLECTED] = [0; NUM_COLLECTED];
    /// `CPickups::NumMessages`
    pub static NUM_MESSAGES @ 0x978678: u16 = 0;
    /// `CPickups::aPickUps`
    pub static PICKUPS @ 0x9788C0: [u8; NUM_PICKUPS * PICKUP_SIZE] = [0; NUM_PICKUPS * PICKUP_SIZE];
    /// `CPickups::PlayerOnWeaponPickup`
    pub static PLAYER_ON_WEAPON_PICKUP @ 0x97D640: i32 = 0;
    /// `CPickups::CollectPickupBuffer`
    pub static COLLECT_PICKUP_BUFFER @ 0x97D644: i32 = 0;
    pub static TEXT_KEY_PROPERTY_CAN_BUY @ 0x859B3C: [u8; 7] = *b"PROP_3\0";
    pub static TEXT_KEY_PROPERTY_CANT_BUY @ 0x859B34: [u8; 7] = *b"PROP_4\0";
    pub static TEXT_KEY_CANCEL @ 0x859B44: [u8; 8] = *b"FESZ_CA\0";
    pub static TEXT_KEY_ALL_SNAPSHOTS @ 0x859B7C: [u8; 7] = *b"SN_ALL\0";
    pub static TEXT_KEY_ONE_SNAPSHOT @ 0x859B74: [u8; 7] = *b"SN_ONE\0";
}

/// The packed position's units per metre, and their size.
pub const POSITION_SCALE: Global<f32> = rdata::EIGHT;
pub const POSITION_UNIT: Global<f32> = rdata::ONE_EIGHTH;
/// The snapshot range at a 90 degree field of view.
const SNAPSHOT_FOV: Global<f32> = rdata::NINETY;
const SNAPSHOT_RANGE: Global<f32> = rdata::TWENTY;
const VISIBLE_RANGE: Global<f32> = rdata::HUNDRED;
/// The German build's two blocked spots of the two-player frenzy pickup, and their radius.
const BLOCKED_SPOT_X: Global<f32> = rdata::ONE_THOUSAND_FOUR_HUNDRED_SEVENTY_NINE;
const BLOCKED_SPOT_Y: Global<f32> = rdata::MINUS_ONE_THOUSAND_SIX_HUNDRED_FIFTY_EIGHT;
const BLOCKED_SPOT_RADIUS: Global<f32> = rdata::TEN;
const MODEL_WEAPON: u8 = 4;
/// The pseudo weapon types `WeaponForModel` gives the armour and health pickups.
const WEAPON_ARMOUR: i32 = 0x30;
const WEAPON_HEALTH: i32 = 0x2F;
const BLIP_PICKUP: u32 = 7;
const STAT_SNAPSHOTS_TAKEN: u16 = 0xE7;
const STAT_SNAPSHOTS_TOTAL: u16 = 0xE8;
const FRONTEND_SNAPSHOT_TAKEN: u32 = 0xD;
const TASK_SIMPLE_JETPACK: i32 = 0x2BD;
const TASK_COMPLEX_USE_GOGGLES: i32 = 0x640;

pub use crate::bindings::clear_blip_for_entity;
pub use crate::bindings::frenzy_on_going;
pub use crate::bindings::german_game;
pub use crate::bindings::get_task_jet_pack;
pub use crate::bindings::intel_find_task_by_type as find_task_by_type;
pub use crate::bindings::is_coop_game_going_on;
pub use crate::bindings::is_player_on_a_mission;
pub use sa_core::bindings::object_ctor_5a1d70 as object_ctor;
pub use crate::bindings::pad_get_target;
pub use crate::bindings::set_orientation as placeable_set_orientation;
pub use crate::bindings::simple_transform_update_rw_matrix;
pub use crate::bindings::entity_update_rw_frame;
pub use sa_input::bindings::get_pad;
pub use sa_core::bindings::make_sure_slot_in_object_pool_is_empty;
pub use sa_core::bindings::matrix_update_rw_matrix;
pub use sa_core::bindings::object_new_at;
pub use sa_core::bindings::stricmp;
pub use crate::bindings::world_add;
pub use crate::bindings::world_remove;
pub use crate::bindings::can_be_used_for_2_player;
pub use crate::bindings::object_create;
pub use crate::bindings::weapon_for_model as weapon_for_model_call;
pub use crate::bindings::entity_register_reference;
pub use sa_core::bindings::get_weapon_info;
orig! {
    /// `CEntity` scalar deleting destructor (vtable slot 0, `delete` with flag 1)
    pub fn entity_vdelete(e: GPtr<u8>, flag: i32) = thiscall vslot 0x0 => unported;
    /// `CBaseModelInfo::GetModelType` (vtable slot 0x10)
    pub fn model_info_get_type(mi: GPtr<u8>) -> u8 = thiscall vslot 0x10 => unported;
    /// `CLocalisation::KillFrenzy` (0x56D2A0)
    pub fn localisation_kill_frenzy() -> u8 = cdecl 0x56D2A0 => unported;
    /// `CPickup::Update(CPlayerPed*, CVehicle*, int32 playerId)` (0x457410)
    pub fn pickup_update(this: GPtr<u8>, ped: GPtr<u8>, veh: GPtr<u8>, id: i32) -> u8 = thiscall 0x457410 => crate::world::mvpd_w5::pickup_update;
    /// `CPad::CollectPickupJustDown` (0x540A70)
    pub fn pad_collect_pickup_just_down(pad: GPtr<u8>) -> u8 = thiscall 0x540A70 => unported;
    /// `CPickups::AddToCollectedPickupsArray(int32)` (0x455240)
    pub fn add_to_collected_pickups_array_call(i: i32) = cdecl 0x455240 => add_to_collected_pickups_array;
}

/// `CPickups::aPickUps`.
pub fn pickups() -> Array<Pickup, NUM_PICKUPS> {
    PICKUPS.place()
}

pub fn pickup(i: u32) -> Pickup {
    pickups().at(i as usize)
}

fn collected() -> Array<Field<i32>, NUM_COLLECTED> {
    PICKUPS_COLLECTED.place()
}

/// `(reference(i) << 16) | i`
fn handle_of(i: u32) -> i32 {
    ((u32::from(pickup(i).reference_index().read()) << 16) | i) as i32
}

/// The validity test of a handle (`-1` → none; reference must match).
fn valid_index(h: i32) -> Option<u32> {
    if h == -1 {
        return None;
    }
    let i = (h as u32) & 0xFFFF;
    if (h as u32 >> 16) as u16 != pickup(i).reference_index().read() {
        return None;
    }
    Some(i)
}

/// `thunk_FUN_0156f730` (stub 0x454920 → 0x156F730, called from `CPickup::Update`): true for 3, 4, 5.
#[hook(addr = 0x454920, conv = cdecl, name = "thunk_FUN_0156f730", expect = "E9 0B AE 11 01")]
pub fn is_type_3_4_5(v: i32) -> u32 {
    matches!(v, 3..=5) as u32
}

#[hook]
impl Pickup {
    /// Each component as `int16(_ftol(v * 8))`.
    #[hook(addr = 0x454960, conv = thiscall, name = "CPickup::SetPosn", expect = "D9 44 24 04 56", this = "CPickup")]
    pub fn set_posn(self, px: f32, py: f32, pz: f32) {
        self.position().x().write(ftol32(x(px).fmul_m(POSITION_SCALE.get())) as i16);
        self.position().y().write(ftol32(x(py).fmul_m(POSITION_SCALE.get())) as i16);
        self.position().z().write(ftol32(x(pz).fmul_m(POSITION_SCALE.get())) as i16);
    }

    /// `out = position * 0.125`; returns `out`.
    #[hook(addr = 0x4549A0, conv = thiscall, name = "CPickup::GetPosn", expect = "51 0F BF 41 14", this = "CPickup")]
    pub fn get_posn(self, out: Vector) -> Vector {
        let c = |v: Field<i16>| xi(i32::from(v.read())).fmul_m(POSITION_UNIT.get()).to_f32();
        out.x().write(c(self.position().x()));
        out.y().write(c(self.position().y()));
        out.z().write(c(self.position().z()));
        out
    }

    /// The 2D distance from the camera below 100 (EAX 0/1).
    #[hook(addr = 0x454C70, conv = thiscall, name = "CPickup::IsVisible", preserve = "edx", expect = "83 EC 10 0F BF 41 10", this = "CPickup")]
    pub fn is_visible(self) -> u32 {
        let px = xi(i32::from(self.position().x().read())).fmul_m(POSITION_UNIT.get());
        let py = xi(i32::from(self.position().y().read())).fmul_m(POSITION_UNIT.get()).to_f32();
        let c = super::common::cam_pos();
        let a = x(c.read()).fsub(px);
        let b = x(c.wrapping_index(1).read()).fsub_m(py);
        let d = b.fmul(b).fadd(a.fmul(a)).fsqrt();
        // fcomp 100; test ah,5; jp: false unless Less
        (!d.fcom(x(VISIBLE_RANGE.get())).test_parity(0x05)) as u32
    }

    #[hook(addr = 0x454CF0, conv = thiscall, name = "CPickup::GetRidOfObjects", expect = "56 8B F1 8B 46 04", this = "CPickup")]
    pub fn get_rid_of_objects(self) {
        self.release_object();
    }

    /// The object removal `GetRidOfObjects` and its inlined copies share: `CWorld::Remove`, `delete` of the
    /// re-read pointer, cleared.
    fn release_object(self) {
        let Some(object) = self.object().read() else {
            return;
        };
        world_remove(object.into());
        if let Some(object) = self.object().read() {
            entity_vdelete(object.into(), 1);
        }
        self.object().write(None);
    }

    /// Hidden during a cut-scene, a kill frenzy that cannot start, a two-player pickup with a second player, the
    /// German build's two-player frenzy near its two blocked spots, in wide screen (but for asset revenue and
    /// one model), and in a co-op game for weapons two players cannot use.
    #[hook(addr = 0x454D20, conv = thiscall, name = "CPickup::PickUpShouldBeInvisible", expect = "A0 51 F8 B5 00", this = "CPickup")]
    pub fn pick_up_should_be_invisible(self) -> u8 {
        if CUTSCENE_RUNNING.get() != 0 {
            return 1;
        }
        let model = self.model_index().read();
        if model == MI_PICKUP_KILLFRENZY.get()
            && (is_player_on_a_mission() != 0 || frenzy_on_going() != 0 || localisation_kill_frenzy() == 0)
        {
            return 1;
        }
        if self.kind().read() == PickupType::TwoPlayer && !find_player_ped(1).is_null() {
            return 1;
        }
        if self.model_index().read() == MI_PICKUP_2P_KILLFRENZY.get() && german_game() != 0 {
            let mut p = [0f32; 3];
            let pp = self.get_posn(Vector::from(GPtr::from_raw(p.as_mut_ptr())));
            let a = x(pp.x().read()).fsub_m(BLOCKED_SPOT_X.get());
            let b = x(pp.y().read()).fsub_m(BLOCKED_SPOT_Y.get());
            if !dist2d(a, b).fcom(x(BLOCKED_SPOT_RADIUS.get())).test_parity(0x05) {
                return 1;
            }
            let v = [2511.0f32, 1208.0, 0.0];
            let mut q = [0f32; 3];
            let qp = self.get_posn(Vector::from(GPtr::from_raw(q.as_mut_ptr())));
            // VectorSub (0x40FE60, inline helper): f32 components
            let dx = x(qp.x().read()).fsub_m(v[0]).to_f32();
            let dy = x(qp.y().read()).fsub_m(v[1]).to_f32();
            if !dist2d(x(dx), x(dy)).fcom(x(BLOCKED_SPOT_RADIUS.get())).test_parity(0x05) {
                return 1;
            }
        }
        if CAMERA_WIDE_SCREEN_ON.get() != 0 && self.kind().read() != PickupType::AssetRevenue && self.model_index().read() != 0x16E {
            return 1;
        }
        if is_coop_game_going_on() != 0 {
            let w = weapon_for_model_call(i32::from(self.model_index().read()));
            if can_be_used_for_2_player(w) == 0 {
                return 1;
            }
        }
        0
    }

    /// `PROP_3` → 1, `PROP_4` → 2 (case-insensitive), anything else and null → 0.
    #[hook(addr = 0x455500, conv = cdecl, name = "CPickup::FindTextIndexForString", expect = "E9 4B 97 11 01")]
    pub fn find_text_index_for_string(s: GPtr<u8>) -> i32 {
        if s.is_null() {
            return 0;
        }
        if stricmp(TEXT_KEY_PROPERTY_CAN_BUY.ptr().cast(), s) == 0 {
            return 1;
        }
        if stricmp(TEXT_KEY_PROPERTY_CANT_BUY.ptr().cast(), s) == 0 { 2 } else { 0 }
    }

    /// 1 → `PROP_3`, 2 → `PROP_4`, else `FESZ_CA`.
    #[hook(addr = 0x455540, conv = cdecl, name = "CPickup::FindStringForTextIndex", expect = "E9 0B 02 11 01")]
    pub fn find_string_for_text_index(i: i32) -> GPtr<u8> {
        match i {
            1 => TEXT_KEY_PROPERTY_CAN_BUY.ptr().cast(),
            2 => TEXT_KEY_PROPERTY_CANT_BUY.ptr().cast(),
            _ => TEXT_KEY_CANCEL.ptr().cast(),
        }
    }

    /// The radar blip of its handle cleared, the object removed and deleted, the type cleared, disabled.
    #[hook(addr = 0x4556C0, conv = thiscall, name = "CPickup::Remove", expect = "56 8B F1 8B C6", this = "CPickup")]
    pub fn remove(self) {
        let i = ((self.ptr().addr() as i32).wrapping_sub(PICKUPS.ptr().addr() as i32)) >> 5;
        clear_blip_for_entity(BLIP_PICKUP, handle_of(i as u32));
        self.release_object();
        let flags = self.flags().read() | PickupFlags::DISABLED;
        self.kind().write(PickupType::None);
        self.flags().write(flags);
    }

    /// `*obj = 0`; nothing more while a cut-scene is loaded (status 2). A weapon model's `GetWeaponInfo` is
    /// called for nothing. With `slot` >= 0 the object goes into that pool slot (`operator new(0x17C, slot << 8)`
    /// and `CObject(model, false)` unless `*obj` is set), else `CObject::Create(model, false)`. The object gets
    /// the pickup's position, the orientation (0, 0, -pi/2), its RW matrix and frame, no gravity, no
    /// collision, explosion proof, the pickup flags, pre-render effects, hidden when the pickup should be
    /// invisible, `RegisterReference(obj)`, the ammo as its bonus value for the bonus and clothes models; out
    /// of stock shop pickups render scorched, properties for sale keep their price (ammo / 5). Every object
    /// access re-reads `*obj`.
    #[hook(addr = 0x4567e0, conv = thiscall, name = "CPickup::GiveUsAPickUpObject", expect = "83 EC 0C 56 8B 74 24 14",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "creates a CObject (object pool, RW clump)")]
    pub fn give_us_a_pick_up_object(self, obj: GPtr<GPtr<u8>>, slot: i32) {
        let object = Field::<Option<Object>>::at(obj.cast());
        object.write(None);
        if CUTSCENE_LOAD_STATUS.get() == 2 {
            return;
        }
        let model = u32::from(self.model_index().read());
        let info = model_infos().at(model as usize).get();
        if model_info_get_type(info.into()) == MODEL_WEAPON {
            let info = WeaponModelInfo::from(model_infos().at(model as usize).get().ptr());
            get_weapon_info(info.weapon_type().read(), 1);
        }
        let o = if slot >= 0 {
            make_sure_slot_in_object_pool_is_empty(slot);
            let cur = obj.read();
            if !cur.is_null() {
                cur
            } else {
                let mem = object_new_at(0x17C, slot << 8);
                let o = if mem.is_null() {
                    GPtr::NULL
                } else {
                    object_ctor(mem, u32::from(self.model_index().read()) as i32, 0)
                };
                obj.write(o);
                o
            }
        } else {
            let o = object_create(u32::from(self.model_index().read()), 0);
            obj.write(o);
            o
        };
        if o.is_null() {
            return;
        }
        let o = Object::from(o);
        o.object_type().write(ObjectType::Decoration);
        let mut tmp = [0f32; 3];
        let p = self.get_posn(Vector::from(GPtr::from_raw(tmp.as_mut_ptr())));
        let (pz, py, px) = (x(p.z().read()).to_f32(), x(p.y().read()).to_f32(), x(p.x().read()).to_f32());
        let o = object.get();
        if o.matrix().is_some() {
            o.matrix().get().pos().x().write(px);
            o.matrix().get().pos().y().write(py);
            o.matrix().get().pos().z().write(pz);
        } else {
            o.placement().posn().x().write(px);
            o.placement().posn().y().write(py);
            o.placement().posn().z().write(pz);
        }
        let o = object.get();
        if i32::from(o.model_index().read() as i16) == i32::from(MI_OYSTER.get()) {
            o.flags().update(|f| f | EntityFlags::UNDERWATER);
        }
        placeable_set_orientation(object.get().into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0xBFC9_0FDB));
        let o = object.get();
        let rw = o.rw_object().read();
        if !rw.is_null() {
            let rw_matrix = rw_frame_matrix(rw);
            match o.matrix().read() {
                None => {
                    simple_transform_update_rw_matrix(o.placement().ptr(), rw_matrix);
                }
                Some(m) => {
                    matrix_update_rw_matrix(m.into(), rw_matrix);
                }
            }
        }
        entity_update_rw_frame(object.get().into());
        object.get().physical_flags().update(|f| f - PhysicalFlags::APPLY_GRAVITY);
        object.get().physical_flags().update(|f| f | PhysicalFlags::EXPLOSION_PROOF);
        object.get().flags().update(|f| f - EntityFlags::USES_COLLISION);
        object.get().object_flags().update(|f| f | ObjectFlags::IS_PICKUP);
        let empty = self.flags().read().contains(PickupFlags::EMPTY);
        object.get().object_flags().update(|f| f.difference(ObjectFlags::IS_EMPTY_PICKUP).union(if empty { ObjectFlags::IS_EMPTY_PICKUP } else { ObjectFlags::empty() }));
        object.get().flags().update(|f| f | EntityFlags::HAS_PRE_RENDER_EFFECTS);
        let invisible = self.pick_up_should_be_invisible() & 1 != 0;
        object.get().object_flags().update(|f| f.difference(ObjectFlags::DO_NOT_RENDER).union(if invisible { ObjectFlags::DO_NOT_RENDER } else { ObjectFlags::empty() }));
        object.get().flags().update(|f| f | EntityFlags::TUNNEL_TRANSITION);
        entity_register_reference(object.get().into(), obj.cast::<u8>());
        let model = self.model_index().read();
        if model == MI_PICKUP_BONUS.get() || model == MI_PICKUP_CLOTHES.get() {
            object.get().bonus_value().write(self.ammo_low_byte().read());
        } else {
            object.get().bonus_value().write(0);
        }
        match self.kind().read() {
            PickupType::InShopOutOfStock => {
                object.get().object_flags().update(|f| f | ObjectFlags::PICKUP_IN_SHOP_OUT_OF_STOCK);
                object.get().physical_flags().update(|f| f | PhysicalFlags::RENDER_SCORCHED);
            }
            PickupType::PropertyForSale => {
                object.get().object_flags().update(|f| f | ObjectFlags::PICKUP_PROPERTY_FOR_SALE);
                let ammo = self.ammo().read() as i32;
                object.get().cost_value().write((ammo / 5) as u16);
            }
            _ => {}
        }
    }
}

/// The RW frame matrix of an RW object (`RwFrameGetMatrix(RpAtomicGetFrame(rw))`: its parent frame +0x10).
fn rw_frame_matrix(rw: GPtr<u8>) -> GPtr<u8> {
    Field::<GPtr<u8>>::at(rw.byte_add(4)).read().byte_add(0x10)
}

/// `CPickups::Init` (stub 0x454A70 → 0x1564650): `NumMessages` = 0; every pickup: type 0, reference 1,
/// object null; the collected array and its index 0; `DisplayHelpMessage` = 10.
#[hook(addr = 0x454A70, conv = cdecl, name = "CPickups::Init", expect = "E9 DB FB 10 01")]
pub fn init() {
    NUM_MESSAGES.set(0);
    for p in pickups().iter() {
        p.kind().write(PickupType::None);
        p.reference_index().write(1);
        p.object().write(None);
    }
    PICKUPS_COLLECTED.set([0; NUM_COLLECTED]);
    COLLECTED_PICKUP_INDEX.set(0);
    DISPLAY_HELP_MESSAGE.set(10);
}

/// `CPickups::ModelForWeapon(eWeaponType)` (stub 0x454AC0 → 0x1568BD0): `GetWeaponInfo(w, 1)->m_nModelId1`.
#[hook(addr = 0x454AC0, conv = cdecl, name = "CPickups::ModelForWeapon", expect = "E9 0B 41 11 01")]
pub fn model_for_weapon(w: i32) -> i32 {
    // the weapon info is sa-weapon's view
    sa_core::field::rd::<i32>(get_weapon_info(w, 1), 0xC)
}

/// `CPickups::WeaponForModel(int32 model)` (0x454AE0): armour for the body armour and adrenaline models,
/// health for the health model and model 0x172; else (model != -1) the weapon type of a weapon model info; else 0.
#[hook(addr = 0x454AE0, conv = cdecl, name = "CPickups::WeaponForModel", expect = "90 90 E9 40 CA FA FF")]
pub fn weapon_for_model(model: i32) -> i32 {
    if model == i32::from(MI_PICKUP_BODYARMOUR.get()) {
        return WEAPON_ARMOUR;
    }
    if model == i32::from(MI_PICKUP_HEALTH.get()) {
        return WEAPON_HEALTH;
    }
    if model == i32::from(MI_PICKUP_ADRENALINE.get()) {
        return WEAPON_ARMOUR;
    }
    if model == 0x172 {
        return WEAPON_HEALTH;
    }
    if model == -1 {
        return 0;
    }
    let info = model_infos().at(model as usize).get();
    if model_info_get_type(info.into()) == MODEL_WEAPON {
        return WeaponModelInfo::from(info.ptr()).weapon_type().read();
    }
    0
}

/// `CPickups::IsPickUpPickedUp(int32 handle)` (stub 0x454B40 → 0x156DA60): finds and clears the handle
/// in the collected array.
#[hook(addr = 0x454B40, conv = cdecl, name = "CPickups::IsPickUpPickedUp", expect = "E9 1B 8F 11 01")]
pub fn is_pick_up_picked_up(h: i32) -> u8 {
    for slot in collected().iter() {
        if slot.read() == h {
            slot.write(0);
            return 1;
        }
    }
    0
}

/// 2D length of `(a.x - c0, a.y - c1)`, summed y² + x² (both orders occur; the sum commutes).
fn dist2d(dx: X87, dy: X87) -> X87 {
    dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt()
}

/// `CPickups::FindPickUpForThisObject(CObject*)` (stub 0x4551C0 → 0x156D870): the first pickup in use
/// whose object is `obj`, else pickup 0.
#[hook(addr = 0x4551C0, conv = cdecl, name = "CPickups::FindPickUpForThisObject", expect = "E9 AB 86 11 01")]
pub fn find_pick_up_for_this_object(obj: GPtr<u8>) -> Pickup {
    for p in pickups().iter() {
        if p.kind().read() != PickupType::None && p.object().read() == obj {
            return p;
        }
    }
    pickup(0)
}

/// `CPickups::PassTime(uint32)` (0x455200): regeneration times of pickups of any type but none and asset
/// revenue decrease by `t`, floored at 0.
#[hook(addr = 0x455200, conv = cdecl, name = "CPickups::PassTime", expect = "8B 54 24 04 B8 CC 88 97 00")]
pub fn pass_time(t: u32) {
    for p in pickups().iter() {
        let kind = p.kind().read();
        if kind == PickupType::None || kind == PickupType::AssetRevenue {
            continue;
        }
        let r = p.regeneration_time().read();
        p.regeneration_time().write(r.saturating_sub(t));
    }
}

/// `CPickups::AddToCollectedPickupsArray(int32 index)` (stub 0x455240 → 0x1561580).
#[hook(addr = 0x455240, conv = cdecl, name = "CPickups::AddToCollectedPickupsArray", expect = "E9 3B C3 10 01")]
pub fn add_to_collected_pickups_array(i: i32) {
    let v = ((u32::from(pickup(i as u32).reference_index().read()) << 16) | i as u32) as i32;
    let idx = COLLECTED_PICKUP_INDEX.get();
    collected().at(usize::from(idx)).write(v);
    let n = idx.wrapping_add(1);
    COLLECTED_PICKUP_INDEX.set(n);
    if n >= NUM_COLLECTED as u16 {
        COLLECTED_PICKUP_INDEX.set(0);
    }
}

/// `CPickups::GetUniquePickupIndex(int32 index)` (0x455280).
#[hook(addr = 0x455280, conv = cdecl, name = "CPickups::GetUniquePickupIndex", expect = "8B 4C 24 04 8B C1")]
pub fn get_unique_pickup_index(i: i32) -> i32 {
    let r = pickup(i as u32).reference_index().read();
    ((u32::from(r) << 16) | i as u32) as i32
}

/// `CPickups::GetActualPickupIndex(int32 handle)` (stub 0x4552A0 → 0x1564BB0): the index, or -1.
#[hook(addr = 0x4552A0, conv = cdecl, name = "CPickups::GetActualPickupIndex", expect = "E9 0B F9 10 01")]
pub fn get_actual_pickup_index(h: i32) -> i32 {
    match valid_index(h) {
        Some(i) => i as i32,
        None => -1,
    }
}

/// `CPickups::RemovePickupObjects` (0x455470): every pickup in use with an object loses it and its
/// visibility.
#[hook(addr = 0x455470, conv = cdecl, name = "CPickups::RemovePickupObjects", expect = "56 BE C4 88 97 00")]
pub fn remove_pickup_objects() {
    for p in pickups().iter() {
        if p.kind().read() == PickupType::None || !p.object().is_some() {
            continue;
        }
        p.release_object();
        p.flags().update(|f| f - PickupFlags::VISIBLE);
    }
}

/// `CPickups::PlayerCanPickUpThisWeaponTypeAtThisMoment(eWeaponType)` (stub 0x4554C0 → 0x156A950):
/// true when the weapon can be aimed with the arm (flag bit 1) or the player has no jetpack task.
#[hook(addr = 0x4554C0, conv = cdecl, name = "CPickups::PlayerCanPickUpThisWeaponTypeAtThisMoment", expect = "E9 8B 54 11 01")]
pub fn player_can_pick_up_this_weapon_type_at_this_moment(w: i32) -> u8 {
    let info = get_weapon_info(w, 1);
    // the weapon info is sa-weapon's view
    if (sa_core::field::rd::<u32>(info, 0x18) >> 1) & 1 != 0 {
        return 1;
    }
    let ped = crate::views::Ped::from(find_player_ped(-1));
    if !get_task_jet_pack(ped.intelligence().read()).is_null() {
        return 0;
    }
    1
}

/// `CPickups::UpdateMoneyPerDay(int32 handle, uint16)` (stub 0x455680 → 0x156B360).
#[hook(addr = 0x455680, conv = cdecl, name = "CPickups::UpdateMoneyPerDay", expect = "E9 DB 5C 11 01")]
pub fn update_money_per_day(h: i32, money: u16) {
    if let Some(i) = valid_index(h) {
        pickup(i).money_per_day().write(money);
    }
}

/// `CPickups::TestForPickupsInBubble(CVector pos, float radius)` (0x456450): any pickup (in use or not)
/// whose 3D distance is below `radius`.
#[hook(addr = 0x456450, conv = cdecl, name = "CPickups::TestForPickupsInBubble", expect = "83 EC 1C B9 D2 88 97 00")]
pub fn test_for_pickups_in_bubble(px: f32, py: f32, pz: f32, radius: f32) -> u8 {
    for p in pickups().iter() {
        let d = pickup_distance(p, [px, py, pz]);
        if !d.fcom(x(radius)).test_parity(0x05) {
            return 1;
        }
    }
    0
}

/// The inlined `DistanceBetweenPoints(GetPosn(), q)` of the pickup loops: the position words times 0.125
/// (x87), `dx` stored f32, `sqrt((dz*dz + dy*dy) + dx*dx)` with `dz` from the stored f32 z.
fn pickup_distance(p: Pickup, q: [f32; 3]) -> X87 {
    let c = |v: Field<i16>| xi(i32::from(v.read())).fmul_m(POSITION_UNIT.get());
    let (cx, cy) = (c(p.position().x()), c(p.position().y()));
    let cz = c(p.position().z()).to_f32();
    let dxf = cx.fsub_m(q[0]).to_f32();
    let b = cy.fsub_m(q[1]);
    let cc = x(cz).fsub_m(q[2]);
    cc.fmul(cc).fadd(b.fmul(b)).fadd(x(dxf).fmul_m(dxf)).fsqrt()
}

use crate::bindings::{
    camera_find_cam_fov, camera_is_sphere_visible_m, garages_trigger_message, get_stat_value, stats_increment_stat,
};
use sa_core::bindings::audio_report_frontend_event;

/// `CPickups::PictureTaken()` (0x456A70, cdecl). Of the snapshot pickups within `90 / FindCamFOV() * 20` of
/// the camera ([`pickup_distance`], stored f32) whose position is visible (`IsSphereVisible(pos, 0.2, view
/// matrix)`, or with the mirror active through the mirror matrix), the nearest (strict `d < best`, best from
/// 999999.88; the visibility is tested before the distance) is taken: `CPickup::Remove` (inlined in the
/// original, same order), player 0's money + 100 (gta-reversed: 100000), the frontend event 13, one more
/// snapshot in the stats. When all are taken: "SN_ALL" and + 100000 to the player in focus; else "SN_ONE" with
/// the two counts.
#[hook(addr = 0x456A70, conv = cdecl, name = "CPickups::PictureTaken", expect = "83 EC 30 55 56 57",
       route = "L2", hazards = "heap-writes",
       note = "removes the photographed snapshot pickup (object deleted), money and stats")]
pub fn picture_taken() {
    let mut best_d = f32::from_bits(0x4974_23FE);
    let mut best: i32 = -1;
    for i in 0..NUM_PICKUPS as u32 {
        let p = pickup(i);
        if p.kind().read() != PickupType::Snapshot {
            continue;
        }
        let cp = super::common::cam_pos();
        let d = pickup_distance(p, [cp.read(), cp.byte_add(4).read(), cp.byte_add(8).read()]).to_f32();
        let fov = camera_find_cam_fov(THE_CAMERA.ptr().cast());
        let lim = fov.fdivr_m(SNAPSHOT_FOV.get()).fmul_m(SNAPSHOT_RANGE.get());
        if lim.fcom(x(d)).test_any(0x41) {
            continue;
        }
        let c = |v: Field<i16>| xi(i32::from(v.read())).fmul_m(POSITION_UNIT.get()).to_f32();
        let mut pos = [c(p.position().x()), c(p.position().y()), c(p.position().z())];
        let pp = GPtr::from_raw(pos.as_mut_ptr()).cast::<u8>();
        let r = f32::from_bits(0x3E4C_CCCD);
        let seen = camera_is_sphere_visible_m(THE_CAMERA.ptr().cast(), pp, r, CAMERA_VIEW_MATRIX.ptr().cast()) != 0
            || (CAMERA_MIRROR_ACTIVE.get() != 0
                && camera_is_sphere_visible_m(THE_CAMERA.ptr().cast(), pp, r, CAMERA_MIRROR_VIEW_MATRIX.ptr().cast())
                    != 0);
        if !seen || x(d).fcom(x(best_d)).test_parity(0x05) {
            continue;
        }
        best = i as i32;
        best_d = d;
    }
    if best < 0 {
        return;
    }
    pickup(best as u32).remove_port();
    player_money(0).update(|m| m.wrapping_add(100));
    audio_report_frontend_event(AUDIO_ENGINE.ptr().cast(), FRONTEND_SNAPSHOT_TAKEN, 0.0, 1.0);
    stats_increment_stat(u32::from(STAT_SNAPSHOTS_TAKEN), 1.0);
    let taken = X87::from_f64_exact(get_stat_value(STAT_SNAPSHOTS_TAKEN)).to_f32();
    let total = X87::from_f64_exact(get_stat_value(STAT_SNAPSHOTS_TOTAL));
    if !total.fcom(x(taken)).test_parity(0x44) {
        garages_trigger_message(TEXT_KEY_ALL_SNAPSHOTS.addr(), -1, 5000, -1);
        player_money(usize::from(PLAYER_IN_FOCUS.get())).update(|m| m.wrapping_add(100_000));
    } else {
        let n2 = ftol32(X87::from_f64_exact(get_stat_value(STAT_SNAPSHOTS_TOTAL)));
        let n1 = ftol32(X87::from_f64_exact(get_stat_value(STAT_SNAPSHOTS_TAKEN)));
        garages_trigger_message(TEXT_KEY_ONE_SNAPSHOT.addr(), n1, 5000, n2);
    }
}

/// `CPickups::GetNewUniquePickupIndex(int32 index)` (0x456A30): reference + 1 (wrapping to 1 from
/// 0xFFFE), the new handle.
#[hook(addr = 0x456A30, conv = cdecl, name = "CPickups::GetNewUniquePickupIndex", expect = "8B 54 24 04 8B C2")]
pub fn get_new_unique_pickup_index(i: i32) -> i32 {
    let reference = pickup(i as u32).reference_index();
    let r = reference.read();
    let n = if r < 0xFFFE { r + 1 } else { 1 };
    reference.write(n);
    ((u32::from(n) << 16) | i as u32) as i32
}

/// `CPickups::RemoveMissionPickUps` (0x456DE0): the mission pickups removed as `CPickup::Remove` does
/// (inlined).
#[hook(addr = 0x456DE0, conv = cdecl, name = "CPickups::RemoveMissionPickUps", expect = "56 57 BE C4 88 97 00")]
pub fn remove_mission_pick_ups() {
    for i in 0..NUM_PICKUPS as u32 {
        let p = pickup(i);
        if p.kind().read() != PickupType::OnceForMission {
            continue;
        }
        clear_blip_for_entity(BLIP_PICKUP, handle_of(i));
        p.release_object();
        let flags = p.flags().read() | PickupFlags::DISABLED;
        p.kind().write(PickupType::None);
        p.flags().write(flags);
    }
}

/// `CPickups::RemovePickUp(int32 handle)` (0x4573D0): `CPickup::Remove` of a valid handle.
#[hook(addr = 0x4573D0, conv = cdecl, name = "CPickups::RemovePickUp", expect = "8B 4C 24 04 83 F9 FF")]
pub fn remove_pick_up(h: i32) {
    if let Some(i) = valid_index(h) {
        pickup(i).remove();
    }
}

/// `max(v - 1, 0)` as the original's `dec; setl; dec; and` sequence.
fn dec_floor0(v: i32) -> i32 {
    let d = v.wrapping_sub(1);
    if d < 0 { 0 } else { d }
}

/// Neither the jetpack nor the goggles task (both looked up on player 0's intelligence).
fn player0_free() -> bool {
    let ped = player_ped(0).get();
    if !find_task_by_type(ped.intelligence().read(), TASK_SIMPLE_JETPACK).is_null() {
        return false;
    }
    let ped = player_ped(0).get();
    find_task_by_type(ped.intelligence().read(), TASK_COMPLEX_USE_GOGGLES).is_null()
}

/// `CPickups::Update` (0x458DE0): not during replay playback. A 1/32 slice of the pickups (by frame
/// counter) updates visibility (creates the object (`GiveUsAPickUpObject` + `CWorld::Add`) when visible and
/// not disabled, removes it when not visible); the collect-button buffer and the weapon-pickup counter count
/// down; then a 1/6 slice runs `CPickup::Update` for player 1 (when free of the two tasks) and for player 2
/// (when present and player 1's intelligence is free of them, as the original tests), recording collected
/// pickups.
#[hook(addr = 0x458DE0, conv = cdecl, name = "CPickups::Update", expect = "51 80 3D 88 30 A4 00 01")]
pub fn update() {
    if REPLAY_MODE.get() == MODE_PLAYBACK {
        return;
    }
    let fc = FRAME_COUNTER.get();
    let c = ((fc & 0x1F) * NUM_PICKUPS as u32) as i32;
    let (start, end) = (c / 32, (c + NUM_PICKUPS as i32) / 32);
    for i in start..end {
        let p = pickup(i as u32);
        if p.kind().read() == PickupType::None {
            continue;
        }
        let visible = p.is_visible();
        let flags = p.flags().read();
        if visible as u8 != 0 {
            let flags = flags | PickupFlags::VISIBLE;
            p.flags().write(flags);
            if !flags.contains(PickupFlags::DISABLED) && !p.object().is_some() {
                p.give_us_a_pick_up_object(p.object().ptr().cast(), -1);
                if let Some(o) = p.object().read() {
                    world_add(o.into());
                }
            }
        } else {
            p.flags().write(flags - PickupFlags::VISIBLE);
            p.release_object();
        }
    }
    if pad_collect_pickup_just_down(get_pad(0)) != 0 {
        COLLECT_PICKUP_BUFFER.set(6);
    } else {
        COLLECT_PICKUP_BUFFER.set(dec_floor0(COLLECT_PICKUP_BUFFER.get()));
    }
    if PLAYER_ON_WEAPON_PICKUP.get() != 0 {
        PLAYER_ON_WEAPON_PICKUP.set(dec_floor0(PLAYER_ON_WEAPON_PICKUP.get()));
    }
    if pad_get_target(get_pad(0)) != 0 {
        COLLECT_PICKUP_BUFFER.set(0);
    }
    let p1 = player0_free();
    let p2 = player_ped(1).is_some() && player0_free();
    let r = (fc % 6) as i32 * NUM_PICKUPS as i32;
    let (start, end) = (r / 6, (r + NUM_PICKUPS as i32) / 6);
    for i in start..end {
        let q = pickup(i as u32);
        if q.kind().read() == PickupType::None || !q.flags().read().contains(PickupFlags::VISIBLE) {
            continue;
        }
        if p1 {
            let focus = i32::from(PLAYER_IN_FOCUS.get());
            let veh = find_player_vehicle(-1, 0);
            let ped = find_player_ped(-1);
            if pickup_update(q.into(), ped, veh, focus) != 0 {
                let h = handle_of(i as u32);
                let idx = COLLECTED_PICKUP_INDEX.get();
                collected().at(usize::from(idx)).write(h);
                let n = idx.wrapping_add(1);
                COLLECTED_PICKUP_INDEX.set(n);
                if n >= NUM_COLLECTED as u16 {
                    COLLECTED_PICKUP_INDEX.set(0);
                }
                continue;
            }
        }
        if p2 && q.kind().read() != PickupType::None && q.flags().read().contains(PickupFlags::VISIBLE) {
            let veh = find_player_vehicle(1, 0);
            let ped = find_player_ped(1);
            if pickup_update(q.into(), ped, veh, 1) != 0 {
                add_to_collected_pickups_array_call(i);
            }
        }
    }
}

/// The first pickup index in `range` whose type satisfies `f`.
fn find_slot(mut range: impl Iterator<Item = usize>, f: impl Fn(PickupType) -> bool) -> Option<usize> {
    range.find(|&i| f(pickups().at(i).kind().read()))
}

/// `CPickups::GenerateNewOne(CVector pos, uint32 model, uint8 type, uint32 ammo, uint32 moneyPerDay, bool
/// isEmpty, const char* message)` (0x456F20, cdecl). The slot: for nautical mines, floating packages or
/// `isEmpty` the last free one, else (or when none) the first free one; then the first money pickup, then the
/// first timed one (none → -1); a reused slot loses its object (`CWorld::Remove`, the re-read pointer deleted
/// through vtable slot 0 with flag 1 when non-null, cleared). Fields in the exe's order: ammo, money per day,
/// the empty flag, type, revenue 0, regeneration time now (+20 s for a timed pickup, +120 s for a slow one,
/// +30 s for money; mines and nautical mines become inactive ones armed in 1.5 s), model, the property text
/// index (`FindTextIndexForString(message)`), position (`_ftol(c * 8.0)`, x87), visibility (`IsVisible()`),
/// object 0; a visible pickup gets `GiveUsAPickUpObject(&object, -1)` and `CWorld::Add(object)` when one was
/// made. The reference goes up by one (restarts at 1 from 0xFFFE); returns `reference << 16 | index`.
#[hook(addr = 0x456f20, conv = cdecl, name = "CPickups::GenerateNewOne", expect = "8A 4C 24 14 80 F9 0D",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "creates the pickup's CObject (object pool) when visible")]
#[allow(clippy::too_many_arguments)]
pub fn generate_new_one(
    px: f32,
    py: f32,
    pz: f32,
    model: u32,
    ty: u32,
    ammo: u32,
    money_per_day: u32,
    is_empty: u32,
    message: GPtr<u8>,
) -> i32 {
    let ty = ty as u8;
    let kind = PickupType::from_raw(ty);
    let empty = is_empty as u8;
    let mut slot = None;
    if kind == PickupType::FloatingPackage || kind == PickupType::NauticalMineInactive || empty != 0 {
        slot = find_slot((0..NUM_PICKUPS).rev(), |t| t == PickupType::None);
    }
    if slot.is_none() {
        slot = find_slot(0..NUM_PICKUPS, |t| t == PickupType::None);
    }
    if slot.is_none() {
        let reuse = find_slot(0..NUM_PICKUPS, |t| t == PickupType::Money)
            .or_else(|| find_slot(0..NUM_PICKUPS, |t| t == PickupType::OnceTimeout || t == PickupType::OnceTimeoutSlow));
        let Some(i) = reuse else {
            return -1;
        };
        let p = pickups().at(i);
        if let Some(object) = p.object().read() {
            world_remove(object.into());
            if let Some(object) = p.object().read() {
                entity_vdelete(object.into(), 1);
            }
            p.object().write(None);
        }
        slot = Some(i);
    }
    let i = slot.unwrap_or_default();
    let p = pickups().at(i);
    p.ammo().write(ammo);
    p.money_per_day().write(money_per_day as u16);
    let empty_flag = if empty & 1 != 0 { PickupFlags::EMPTY } else { PickupFlags::empty() };
    let flags = p.flags().read().intersection(PickupFlags::from_bits_retain(0xF8)).union(empty_flag);
    let now = TIME_MS.get();
    p.kind().write(kind);
    p.revenue_value().write(f32::from_bits(0));
    p.regeneration_time().write(now);
    p.flags().write(flags);
    match kind {
        PickupType::OnceTimeout => p.regeneration_time().write(now.wrapping_add(20000)),
        PickupType::OnceTimeoutSlow => p.regeneration_time().write(now.wrapping_add(120000)),
        PickupType::Money => p.regeneration_time().write(now.wrapping_add(30000)),
        PickupType::MineInactive | PickupType::MineArmed => {
            p.kind().write(PickupType::MineInactive);
            p.regeneration_time().write(now.wrapping_add(1500));
        }
        PickupType::NauticalMineInactive | PickupType::NauticalMineArmed => {
            p.kind().write(PickupType::NauticalMineInactive);
            p.regeneration_time().write(now.wrapping_add(1500));
        }
        _ => {}
    }
    p.model_index().write(model as u16);
    let text = Pickup::find_text_index_for_string(message) as u8;
    p.property_text_index().set(text);
    p.position().x().write(ftol32(x(px).fmul_m(POSITION_SCALE.get())) as i16);
    p.position().y().write(ftol32(x(py).fmul_m(POSITION_SCALE.get())) as i16);
    p.position().z().write(ftol32(x(pz).fmul_m(POSITION_SCALE.get())) as i16);
    let visible = p.is_visible() as u8 & 1 != 0;
    let flags = p.flags().read().difference(PickupFlags::VISIBLE).union(if visible { PickupFlags::VISIBLE } else { PickupFlags::empty() });
    p.flags().write(flags);
    p.object().write(None);
    if flags.contains(PickupFlags::VISIBLE) {
        p.give_us_a_pick_up_object(p.object().ptr().cast(), -1);
        if let Some(object) = p.object().read() {
            world_add(object.into());
        }
    }
    let reference = p.reference_index().read();
    let reference = if reference < 0xFFFE { reference + 1 } else { 1 };
    p.reference_index().write(reference);
    ((u32::from(reference) << 16) | i as u32) as i32
}

pub const HOOKS: &[HookReg] = &[
    HOOK_PICKUP_GIVE_US_A_PICK_UP_OBJECT,
    HOOK_GENERATE_NEW_ONE,
    HOOK_UPDATE,
    HOOK_IS_TYPE_3_4_5,
    HOOK_PICKUP_SET_POSN,
    HOOK_PICKUP_GET_POSN,
    HOOK_INIT,
    HOOK_MODEL_FOR_WEAPON,
    HOOK_WEAPON_FOR_MODEL,
    HOOK_IS_PICK_UP_PICKED_UP,
    HOOK_PICKUP_IS_VISIBLE,
    HOOK_PICKUP_GET_RID_OF_OBJECTS,
    HOOK_PICKUP_PICK_UP_SHOULD_BE_INVISIBLE,
    HOOK_FIND_PICK_UP_FOR_THIS_OBJECT,
    HOOK_PASS_TIME,
    HOOK_ADD_TO_COLLECTED_PICKUPS_ARRAY,
    HOOK_GET_UNIQUE_PICKUP_INDEX,
    HOOK_GET_ACTUAL_PICKUP_INDEX,
    HOOK_REMOVE_PICKUP_OBJECTS,
    HOOK_PLAYER_CAN_PICK_UP_THIS_WEAPON_TYPE_AT_THIS_MOMENT,
    HOOK_PICKUP_FIND_TEXT_INDEX_FOR_STRING,
    HOOK_PICKUP_FIND_STRING_FOR_TEXT_INDEX,
    HOOK_UPDATE_MONEY_PER_DAY,
    HOOK_PICKUP_REMOVE,
    HOOK_TEST_FOR_PICKUPS_IN_BUBBLE,
    HOOK_GET_NEW_UNIQUE_PICKUP_INDEX,
    HOOK_REMOVE_MISSION_PICK_UPS,
    HOOK_REMOVE_PICK_UP,
    HOOK_PICTURE_TAKEN,
];
