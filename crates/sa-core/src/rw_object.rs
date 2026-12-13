//! RenderWare's object macros on the typed views: an object's parent pointer is a frame for an atomic, a clump
//! and a frame (`RpAtomicGetFrame`, `RpClumpGetFrame`, `RwFrameGetParent` all read `rwObjectGetParent`).

use crate::view::Field;
use crate::views::{RpAtomic, RpClump, RwFrame};

impl RpAtomic {
    #[inline(always)]
    pub fn frame(self) -> Field<Option<RwFrame>> {
        Field::at(self.object().object().parent().ptr())
    }

    /// `RpAtomicGetFlags` / `RpAtomicSetFlags` (rpATOMICCOLLISIONTEST 1, rpATOMICRENDER 4).
    #[inline(always)]
    pub fn flags(self) -> Field<u8> {
        self.object().object().flags()
    }
}

impl RpClump {
    #[inline(always)]
    pub fn frame(self) -> Field<Option<RwFrame>> {
        Field::at(self.object().parent().ptr())
    }
}

impl RwFrame {
    #[inline(always)]
    pub fn parent(self) -> Field<Option<RwFrame>> {
        Field::at(self.object().parent().ptr())
    }
}
