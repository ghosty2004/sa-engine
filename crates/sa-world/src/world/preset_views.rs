//! `RsSetPresetView`: the skeleton's debug camera presets (a linked list read from `presets.dat`), one of which
//! the camera's frame and clip planes are set from.

use sa_core::abi::HookReg;
use sa_core::bindings::{rw_camera_set_far_clip_plane, rw_camera_set_near_clip_plane, rw_frame_rotate,
                        rw_frame_update_objects};
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::views::RwV3d;
use sa_core::hook;

use crate::bindings::{rw_frame_set_identity, rw_frame_translate};

sa_core::globals! {
    list GLOBALS;
    /// Number of preset views
    pub static PRESET_VIEW_COUNT @ 0xC17080: i32 = 0;
    /// The last-read preset (the list is built by prepending)
    pub static PRESET_VIEWS @ 0xC1707C: GPtr<u8> = GPtr::NULL;
    /// Index of the preset in use
    pub static CURRENT_PRESET_VIEW @ 0x8D2E30: i32 = -1;
    pub static PRESET_X_AXIS @ 0x8D2E00: [f32; 3] = [1.0, 0.0, 0.0];
    pub static PRESET_Y_AXIS @ 0x8D2E0C: [f32; 3] = [0.0, 1.0, 0.0];
}

/// `rwCOMBINEPOSTCONCAT`
const COMBINE_POSTCONCAT: u32 = 2;

sa_core::view!(pub struct PresetView, size 0x24);

impl PresetView {
    #[inline(always)]
    fn position(self) -> RwV3d {
        self.field(0x0)
    }

    #[inline(always)]
    fn elevation(self) -> Field<f32> {
        self.field(0xC)
    }

    #[inline(always)]
    fn azimuth(self) -> Field<f32> {
        self.field(0x10)
    }

    #[inline(always)]
    fn near_clip(self) -> Field<f32> {
        self.field(0x14)
    }

    #[inline(always)]
    fn far_clip(self) -> Field<f32> {
        self.field(0x18)
    }

    #[inline(always)]
    fn next(self) -> Field<GPtr<u8>> {
        self.field(0x20)
    }
}

sa_core::view!(pub struct RwCameraObject, size 0x8);

impl RwCameraObject {
    #[inline(always)]
    fn frame(self) -> Field<GPtr<u8>> {
        self.field(0x4)
    }
}

/// `RsSetPresetView(camera, index)`: with a camera and `index` in range the preset `count - 1 - index` along the
/// list (stopping at a null link) is applied: identity, rotate by -elevation about X, by azimuth about Y
/// (post-concatenated), translate to the position (post-concatenated), update, clip planes. 1, else 0.
#[hook(addr = 0x619780, conv = cdecl, name = "RsSetPresetView", expect = "53 8B 5C 24 08 85 DB",
       unverified = "frontier-rest-3", route = "L2", hazards = "none")]
pub fn rs_set_preset_view(camera: GPtr<u8>, index: i32) -> i32 {
    let count = PRESET_VIEW_COUNT.get();
    if camera.is_null() || count == 0 || index >= count || index < 0 {
        return 0;
    }
    let frame = RwCameraObject::from_ptr(camera).frame().read();
    CURRENT_PRESET_VIEW.set(index);
    let mut view = PRESET_VIEWS.get();
    let mut steps = count - index - 1;
    while steps > 0 && !view.is_null() {
        view = PresetView::from_ptr(view).next().read();
        steps -= 1;
    }
    let view = PresetView::from_ptr(view);
    rw_frame_set_identity(frame);
    rw_frame_rotate(frame, PRESET_X_AXIS.ptr().cast(), -view.elevation().read(), 0);
    rw_frame_rotate(frame, PRESET_Y_AXIS.ptr().cast(), view.azimuth().read(), COMBINE_POSTCONCAT);
    rw_frame_translate(frame, view.position().ptr(), COMBINE_POSTCONCAT);
    rw_frame_update_objects(frame);
    rw_camera_set_near_clip_plane(camera, view.near_clip().read());
    rw_camera_set_far_clip_plane(camera, view.far_clip().read());
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_RS_SET_PRESET_VIEW];
