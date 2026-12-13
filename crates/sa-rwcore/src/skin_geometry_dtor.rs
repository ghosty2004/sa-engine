//! The RpSkin geometry extension destructor (batch `std8-rw-1`), ported from the 1.0 US bytes; it replaces
//! sa-game's stand-in, which handled only the case without a skin. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use crate::skin::SKIN_GEOMETRY_OFFSET;
use crate::skin::SKIN_FREELIST;

use crate::common::{p8, rd, rw_free, rw_memory_free, wr};
use crate::views::RpSkin;

use crate::bindings::skin_deinitialize;
use crate::bindings::skin_split_data_destroy;


/// The RpSkin geometry extension destructor (0x7C6A10, cdecl `(object, offset, size)`, returns `object`): with a
/// skin, `_rpSkinDeinitialize(geometry)`, `RwFree` of the skin's bone data (+0x3C) when set,
/// `_rpSkinSplitDataDestroy(skin)`, the skin back to the skin freelist (`RwFreeListFree`) and the extension slot
/// cleared.
#[hook(addr = 0x7C6A10, conv = cdecl, name = "cb_SKINPLUGIN_RpGeometry_Dtor", expect = "A1 A8 78 C9 00 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn skin_geometry_dtor(obj: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    let off = SKIN_GEOMETRY_OFFSET.get() as u32 as isize;
    let skin = p8(rd::<u32>(obj, off));
    if skin.is_null() {
        return obj;
    }
    skin_deinitialize(obj);
    let bones = p8(RpSkin::from(skin).unaligned().read());
    if !bones.is_null() {
        rw_free(bones);
    }
    skin_split_data_destroy(skin);
    rw_memory_free(p8(SKIN_FREELIST.get()), skin);
    wr::<u32>(obj, SKIN_GEOMETRY_OFFSET.get() as u32 as isize, 0);
    obj
}

pub const HOOKS: &[HookReg] = &[HOOK_SKIN_GEOMETRY_DTOR];
