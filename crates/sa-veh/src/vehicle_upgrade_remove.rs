//! Removing a vehicle upgrade and the
//! atomic callback that destroys an upgrade atomic. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{model_info, rd, wr};

use crate::bindings::vis_get_model_info;
use sa_rwcore::bindings::rp_atomic_destroy;
use sa_rwcore::bindings::rp_clump_for_all_atomics;
use sa_core::bindings::rw_frame_destroy;
use sa_stream::bindings::find_other_upgrade;
use sa_stream::bindings::get_atomic_id as vis_get_atomic_id;
use sa_stream::bindings::model_info_remove_ref;
use sa_stream::bindings::rp_clump_remove_atomic;
use sa_core::view::View;
orig! {
    fn clear_vehicle_upgrade_flags(v: GPtr<u8>, unused: u32, comp: u32) -> u8 = thiscall 0x6D3210 => crate::vehicle2::clear_vehicle_upgrade_flags;
    fn remove_replacement_upgrade(v: GPtr<u8>, node: u32) = thiscall 0x6D39E0 => crate::vehicle2::remove_replacement_upgrade;
}

const REMOVE_UPGRADE_CB: u32 = 0x006D_3300;

fn upgrade_kind(mi: GPtr<u8>) -> (u32, bool) {
    let w = u32::from(rd::<u16>(mi, 0x12));
    ((w >> 10) & 0x1F, w & 0x100 != 0)
}

fn remove_parts(this: Vehicle, t: u32, replacement: bool) -> bool {
    if replacement {
        remove_replacement_upgrade(this.into(), t);
        true
    } else {
        rp_clump_for_all_atomics(this.rw_object().read(), REMOVE_UPGRADE_CB, GPtr::<u8>::addr(GPtr::from_addr(t as usize)) as u32);
        false
    }
}

#[hook(addr = 0x6DF930, conv = thiscall, name = "CVehicle::RemoveVehicleUpgrade", this = "CVehicle",
       expect = "55 8B 6C 24 08",
       route = "L2", hazards = "heap-writes",
       note = "destroys RW atomics/frames of the clump")]
pub fn remove_vehicle_upgrade(this: Vehicle, model: i32) {
    let mi = model_info(model);
    let (t, _) = upgrade_kind(mi);
    if clear_vehicle_upgrade_flags(this.into(), model as u32, t) != 0 {
        return;
    }
    let other = i32::from(find_other_upgrade(GPtr::from_addr(0xB4_E6D8), model as i16) as i16);
    let (t, repl) = upgrade_kind(mi);
    if remove_parts(this, t, repl) && t == 2 {
        this.wheel_scale().write(1.0);
        remove_replacement_upgrade(this.into(), 5);
        remove_replacement_upgrade(this.into(), 4);
        remove_replacement_upgrade(this.into(), 7);
    }
    if other != -1 {
        let (t2, repl2) = upgrade_kind(model_info(other));
        remove_parts(this, t2, repl2);
    }
    for k in 0..15isize {
        let o = 0x43A + 2 * k;
        if i32::from(rd::<i16>(this.ptr(), o)) == model {
            wr::<u16>(this.ptr(), o, 0xFFFF);
        }
    }
}

#[hook(addr = 0x6D3300, conv = cdecl, name = "CVehicle::RemoveUpgradeCB",
       expect = "56 8B 74 24 08",
       route = "L2", hazards = "heap-writes",
       note = "destroys RW atomics/frames")]
pub fn remove_upgrade_cb(atomic: GPtr<u8>, ty: u32) -> GPtr<u8> {
    if vis_get_atomic_id(atomic) & 0x800 == 0 {
        return atomic;
    }
    let (t, repl) = upgrade_kind(vis_get_model_info(atomic));
    if ty != t || repl {
        return atomic;
    }
    let mi = vis_get_model_info(atomic);
    let frame = rd::<GPtr<u8>>(atomic, 4);
    rp_clump_remove_atomic(rd::<GPtr<u8>>(atomic, 0x3C), atomic);
    rp_atomic_destroy(atomic);
    rw_frame_destroy(frame);
    if !mi.is_null() {
        model_info_remove_ref(mi.cast::<sa_stream::shared::CBaseModelInfo>());
    }
    atomic
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_REMOVE_VEHICLE_UPGRADE, HOOK_REMOVE_UPGRADE_CB];
