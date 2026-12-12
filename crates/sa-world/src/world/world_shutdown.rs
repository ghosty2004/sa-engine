//! `CWorld::ShutDown`: every entity of the LOD, repeat-sector and sector lists removed and deleted, the lists
//! flushed (a debug line for every one that is still not empty), then the moving and control-code lists and
//! the players' data. Ported from the 1.0 US bytes (gta-reversed `World.cpp` as a reading aid).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::views::Entity;
use crate::world::cworld::PLAYER_SLOTS;
use sa_core::{hook, orig};

use crate::bindings::{flush_single, remove_from_moving_list};
use crate::physical::shared::MOVING_LIST_HEAD;
use crate::world::object::OBJECTS_WITH_CONTROL_CODE;
use crate::world::replay_playback::player_ped_data_deallocate;
use sa_core::bindings::ptr_list_double_link_flush as flush_double;
use sa_core::pools::call::delete_entity;
use sa_stream::fileloader::G_STRING;

sa_core::globals! {
    list GLOBALS;
    /// `CWorld::ms_aSectors` (120 x 120: buildings `CPtrListSingleLink`, dummies `CPtrListDoubleLink`)
    pub static SECTORS @ 0xB7D0B8: [[GPtr<u8>; 2]; 14400] = [[GPtr::NULL; 2]; 14400];
    /// `CWorld::ms_aRepeatSectors` (16 x 16: vehicles, peds, objects)
    pub static REPEAT_SECTORS @ 0xB992B8: [[GPtr<u8>; 3]; 256] = [[GPtr::NULL; 3]; 256];
    /// `CWorld::ms_aLodPtrLists` (30 x 30 single-link lists)
    pub static LOD_PTR_LISTS @ 0xB99EB8: [GPtr<u8>; 900] = [GPtr::NULL; 900];
    /// "Building overlap list %d,%d not empty\n"
    pub static MSG_BUILDING_LIST @ 0x864F30: [u8; 39] = *b"Building overlap list %d,%d not empty\n\0";
    /// "Dummy overlap list %d,%d not empty\n"
    pub static MSG_DUMMY_LIST @ 0x864F0C: [u8; 36] = *b"Dummy overlap list %d,%d not empty\n\0";
    /// "Vehicle overlap list %d,%d not empty\n"
    pub static MSG_VEHICLE_LIST @ 0x864EE4: [u8; 38] = *b"Vehicle overlap list %d,%d not empty\n\0";
    /// "Ped overlap list %d,%d not empty\n"
    pub static MSG_PED_LIST @ 0x864EC0: [u8; 34] = *b"Ped overlap list %d,%d not empty\n\0";
    /// "Object overlap list %d,%d not empty\n"
    pub static MSG_OBJECT_LIST @ 0x864E98: [u8; 37] = *b"Object overlap list %d,%d not empty\n\0";
}

orig! {
    /// `CIplStore::Shutdown()` (0x405FA0)
    fn ipl_store_shutdown() = cdecl 0x405FA0 => unported;
    /// `CEntity::Remove()` (vtable +0xC)
    fn entity_remove(e: GPtr<u8>) = thiscall vslot 0xC => unported;
    /// CRT `sprintf(buf, fmt, x, y)` (0x821BB5)
    fn sprintf_xy(buf: GPtr<u8>, fmt: GPtr<u8>, x: i32, y: i32) -> i32 = cdecl 0x821BB5 => unported;
}

/// The list at `head` (any `CPtrNode`: +0 item, +4 next): each entity is removed from the world (vtable),
/// a moving one (type 2..4) also from the moving list, and deleted (scalar deleting destructor, flag 1).
fn delete_entities_in_list(head: GPtr<GPtr<u8>>) {
    let mut node = head.read();
    while !node.is_null() {
        let item = node.cast::<GPtr<u8>>();
        let e = item.read();
        let next = item.wrapping_index(1).read();
        entity_remove(e);
        let kind = Entity::from(e).info().kind().get();
        if kind > 1 && kind < 5 {
            remove_from_moving_list(e);
        }
        let e = item.read();
        if !e.is_null() {
            delete_entity(e, 1);
        }
        node = next;
    }
}

/// `sprintf(gString, msg, index % 120, index / 120)` (the original divides the repeat-sector index by 120 too).
fn report_not_empty(msg: GPtr<u8>, index: i32) {
    sprintf_xy(G_STRING.ptr().cast(), msg, index % 120, index / 120);
}

/// `CWorld::ShutDown()` (0x564050, cdecl).
#[hook(addr = 0x564050, conv = cdecl, name = "CWorld::ShutDown", expect = "51 53 55 56 57 E8 46 1F EA FF",
       unverified = "frontier-rest-2", route = "L3-only", hazards = "heap-writes",
       note = "exit path: needs an exit recording")]
pub fn shut_down() {
    ipl_store_shutdown();
    let lod = LOD_PTR_LISTS.ptr().cast::<GPtr<u8>>();
    for i in 0..900 {
        delete_entities_in_list(lod.wrapping_index(i));
    }
    let rep = REPEAT_SECTORS.ptr().cast::<GPtr<u8>>();
    for i in 0..256 * 3 {
        delete_entities_in_list(rep.wrapping_index(i));
    }
    let sec = SECTORS.ptr().cast::<GPtr<u8>>();
    for i in 0..14400 {
        let buildings = sec.wrapping_index(2 * i);
        let dummies = sec.wrapping_index(2 * i + 1);
        delete_entities_in_list(buildings);
        delete_entities_in_list(dummies);
        flush_single(buildings.cast());
        flush_double(dummies.cast());
    }
    for i in 0..14400 {
        let buildings = sec.wrapping_index(2 * i);
        if !buildings.read().is_null() {
            report_not_empty(MSG_BUILDING_LIST.ptr().cast(), i);
            flush_single(buildings.cast());
        }
        let dummies = sec.wrapping_index(2 * i + 1);
        if !dummies.read().is_null() {
            report_not_empty(MSG_DUMMY_LIST.ptr().cast(), i);
            flush_double(dummies.cast());
        }
    }
    let msgs = [MSG_VEHICLE_LIST.ptr().cast(), MSG_PED_LIST.ptr().cast(), MSG_OBJECT_LIST.ptr().cast()];
    for i in 0..256 {
        for (k, msg) in msgs.iter().enumerate() {
            let list = rep.wrapping_index(3 * i + k as i32);
            if !list.read().is_null() {
                report_not_empty(*msg, i);
                flush_double(list.cast());
            }
        }
    }
    flush_double(MOVING_LIST_HEAD.ptr().cast());
    flush_double(OBJECTS_WITH_CONTROL_CODE.ptr().cast());
    let players = PlayerInfo::from_ptr(PLAYER_SLOTS.ptr().cast());
    for i in 0..2 {
        player_ped_data_deallocate(players.offset(i).player_data().ptr());
    }
}

sa_core::view!(struct PlayerInfo, size 0x190);

impl PlayerInfo {
    /// `CPlayerInfo::m_PlayerData` (`CPlayerPedData`, embedded)
    #[inline(always)]
    fn player_data(self) -> Field<u8> {
        self.field(0x4)
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_SHUT_DOWN];
