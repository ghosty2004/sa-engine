//! Small `CCollision` / `CTempColModels` helpers around the camera and the temporary col models.
//! Ported from the 1.0 US bytes; gta-reversed `Collision.cpp`/`TempColModels.cpp` as reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::{GBool, GPtr};
use sa_core::{hook, orig};

sa_core::globals! {
    list GLOBALS;
    /// `CCollision::bCamCollideWithPeds`
    pub static CAM_COLLIDE_WITH_PEDS @ 0x8A5B17: GBool = GBool::TRUE;
    /// `gnTop` (camera collision sector rect, inclusive)
    pub static GN_TOP @ 0x965590: i32 = 0;
    /// `gnRight`
    pub static GN_RIGHT @ 0x965594: i32 = 0;
    /// `gnBottom`
    pub static GN_BOTTOM @ 0x965598: i32 = 0;
    /// `gnLeft`
    pub static GN_LEFT @ 0x96559C: i32 = 0;
    /// `gpMadeInvisibleEntities[10]`
    pub static MADE_INVISIBLE_ENTITIES @ 0x9655A0: [GPtr<u8>; 10] = [GPtr::NULL; 10];
    /// `gNumEntitiesSetInvisible`
    pub static NUM_ENTITIES_SET_INVISIBLE @ 0x9655DC: i32 = 0;
}

pub use crate::bindings::entity_clean_up_old_reference as clean_up_old_reference;
pub use sa_stream::bindings::col_model_remove_collision_volumes;
orig! {
    /// `CCollision::CheckCameraCollisionPeds(int32 x, int32 y, const CVector& pos, const CVector& dir,
    /// float& t)` (0x415320)
    pub fn check_camera_collision_peds(x: i32, y: i32, pos: GPtr<f32>, dir: GPtr<f32>, t: GPtr<f32>) -> u8
        = cdecl 0x415320 => unported;
}

pub fn col_model_rcv_port(cm: GPtr<u8>) {
    crate::collision::data::col_model_remove_collision_volumes(cm.cast())
}

/// `CCollision::CheckPeds(const CVector& pos, const CVector& dir, float& t)` (stub 0x4154A0 →
/// 0x1567650, AL): false when `bCamCollideWithPeds` is clear; otherwise `CheckCameraCollisionPeds` for
/// every sector `x` in `gnLeft..=gnRight`, `y` in `gnBottom..=gnTop` (rows outer, bounds re-read
/// once), true when any call returns true.
#[hook(addr = 0x4154A0, conv = cdecl, name = "CCollision::CheckPeds", expect = "E9 AB 21 15 01")]
pub fn check_peds(pos: GPtr<f32>, dir: GPtr<f32>, t: GPtr<f32>) -> u8 {
    if !CAM_COLLIDE_WITH_PEDS.get().get() {
        return 0;
    }
    let (right, left, bottom, top) = (GN_RIGHT.get(), GN_LEFT.get(), GN_BOTTOM.get(), GN_TOP.get());
    let mut found = 0u8;
    let mut y = bottom;
    while y <= top {
        let mut x = left;
        while x <= right {
            if check_camera_collision_peds(x, y, pos, dir, t) != 0 {
                found = 1;
            }
            x += 1;
        }
        y += 1;
    }
    found
}

/// `CCollision::ResetMadeInvisibleObjects` (stub 0x415540 → 0x156D280): every non-null entry of the
/// first `gNumEntitiesSetInvisible` (re-read each step) gets flag 0x80 (+0x1C), its reference cleaned
/// up and the slot cleared; then the count is 0.
#[hook(addr = 0x415540, conv = cdecl, name = "CCollision::ResetMadeInvisibleObjects", expect = "E9 3B 7D 15 01")]
pub fn reset_made_invisible_objects() {
    let arr = MADE_INVISIBLE_ENTITIES.ptr().cast::<GPtr<u8>>();
    let mut i = 0;
    while i < NUM_ENTITIES_SET_INVISIBLE.get() {
        let slot = arr.wrapping_index(i);
        let e = slot.read();
        if !e.is_null() {
            let f = e.byte_add(0x1C).cast::<u32>();
            f.write(f.read() | 0x80);
            let e = slot.read();
            if !e.is_null() {
                clean_up_old_reference(e.into(), slot.cast::<u8>());
            }
            slot.write(GPtr::NULL);
        }
        i += 1;
    }
    NUM_ENTITIES_SET_INVISIBLE.set(0);
}

/// `CTempColModels::Shutdown` (stub 0x41B360 → 0x156CBC0): `RemoveCollisionVolumes` of the twelve
/// single temp models (0x968A00, 0x968DF0, ... 0x968FD0, as listed) and then of the 20 models of the
/// array at 0x968A30.
#[hook(addr = 0x41B360, conv = cdecl, name = "CTempColModels::Shutdown", expect = "E9 5B 18 15 01")]
pub fn temp_col_models_shutdown() {
    const SINGLE: [usize; 12] = [
        0x968A00, 0x968DF0, 0x968E20, 0x968E50, 0x968E80, 0x968EB0, 0x968EE0, 0x968F10, 0x968F40, 0x968F70,
        0x968FA0, 0x968FD0,
    ];
    for a in SINGLE {
        col_model_remove_collision_volumes(GPtr::<u8>::cast::<crate::collision::shared::CColModel>(temp_model(a)).cast::<u8>());
    }
    for i in 0..20 {
        col_model_remove_collision_volumes(GPtr::<u8>::cast::<crate::collision::shared::CColModel>(temp_model(0x968A30 + 0x30 * i)).cast::<u8>());
    }
}

use sa_core::field::pa as temp_model;
use sa_stream::views::ColBox;
use sa_core::view::View;

pub use sa_stream::bindings::col_model_allocate_data as col_model_allocate_data_call;
pub use crate::bindings::col_line_set as col_line_set_call;
pub use crate::bindings::box_set as box_set_call;
pub use crate::bindings::col_sphere_set as col_sphere_set_call;
pub use crate::bindings::sphere_set as sphere_set_call;

fn copy3(dst: GPtr<u8>, src: GPtr<u32>) {
    for i in 0..3 {
        dst.byte_add(4 * i).cast::<u32>().write(src.wrapping_index(i as i32).read());
    }
}

/// `CSphere::Set(float radius, const CVector& center)` (stub 0x40FCF0 → 0x1567080, thiscall): +0xC = radius,
/// +0..+8 = center (dword copies).
#[hook(addr = 0x40FCF0, conv = thiscall, name = "CSphere::Set", expect = "E9 8B 73 15 01",
       route = "L1-pure", hazards = "none", recs = "boot")]
pub fn sphere_set(this: GPtr<u8>, radius: u32, center: GPtr<u32>) {
    this.byte_add(0xC).cast::<u32>().write(radius);
    copy3(this, center);
}

/// `CBox::Set(const CVector& min, const CVector& max)` (stub 0x40EDE0 → 0x1563AF0, thiscall): +0 = min,
/// +0xC = max (dword copies).
#[hook(addr = 0x40EDE0, conv = thiscall, name = "CBox::Set", expect = "E9 0B 4D 15 01",
       route = "L1-pure", hazards = "none", recs = "boot")]
pub fn box_set(this: GPtr<u8>, min: GPtr<u32>, max: GPtr<u32>) {
    copy3(this, min);
    copy3(this.byte_add(0xC), max);
}

/// `CBox::Recalc()` (0x40EE20, thiscall): per axis, a min (+0, +4, +8) above its max (+0xC, +0x10, +0x14) swaps the
/// two (the max gets the min through `fld`/`fstp`, the min the max's raw dword); NaN compares leave the pair.
#[hook(addr = 0x40EE20, conv = thiscall, name = "CBox::Recalc", expect = "D9 01 D8 59 0C DF E0",
       route = "L1-pure", hazards = "none", recs = "grove-walk")]
pub fn box_recalc(this: GPtr<u8>) {
    for o in [0isize, 4, 8] {
        let lo = this.byte_add(o).cast::<f32>();
        let hi = this.byte_add(o + 0xC).cast::<f32>();
        let a = sa_math::x87::X87::from_f32(lo.read());
        if !a.fcom(sa_math::x87::X87::from_f32(hi.read())).test_any(0x41) {
            let raw = hi.cast::<u32>().read();
            hi.write(a.to_f32());
            lo.cast::<u32>().write(raw);
        }
    }
}

/// `CColSphere::Set(radius, center, material, piece, lighting)` (0x40FD10, thiscall): the sphere, then the
/// three bytes at +0x10, +0x11, +0x12.
#[hook(addr = 0x40FD10, conv = thiscall, name = "CColSphere::Set", expect = "8B 44 24 04 8B 54 24 08",
       route = "L1-pure", hazards = "none", recs = "boot")]
pub fn col_sphere_set(this: GPtr<u8>, radius: u32, center: GPtr<u32>, material: u32, piece: u32, light: u32) {
    this.byte_add(0xC).cast::<u32>().write(radius);
    copy3(this, center);
    this.byte_add(0x10).write(material as u8);
    this.byte_add(0x11).write(piece as u8);
    this.byte_add(0x12).write(light as u8);
}

/// `CColLine::Set(const CVector& start, const CVector& end)` (stub 0x40EF10 → 0x156D710, thiscall): +0 =
/// start, +0x10 = end (dword copies; the w components are left).
#[hook(addr = 0x40EF10, conv = thiscall, name = "CColLine::Set", expect = "E9 FB E7 15 01",
       route = "L1-pure", hazards = "none", recs = "boot")]
pub fn col_line_set(this: GPtr<u8>, start: GPtr<u32>, end: GPtr<u32>) {
    copy3(this, start);
    copy3(this.byte_add(0x10), end);
}

/// `CColBox::Set(const CVector& min, const CVector& max, uint8 material, uint8 piece, uint8 lighting)`
/// (stub 0x40EE70, body 0x1567850, `ret 0x14`): min +0, max +0xC, surface bytes +0x18..+0x1A (STD-6).
#[hook(addr = 0x40EE70, conv = thiscall, name = "CColBox::Set", expect = "E9 DB 89 15 01", this = "CColBox",
       route = "L1-pure", hazards = "none", recs = "new-game")]
pub fn col_box_set(this: ColBox, min: GPtr<u8>, max: GPtr<u8>, material: u32, piece: u32, lighting: u32) {
    for i in 0..3isize {
        this.ptr().byte_add(i * 4).cast::<u32>().write(min.byte_add(i * 4).cast::<u32>().read());
    }
    for i in 0..3isize {
        this.ptr().byte_add(0xC + i * 4).cast::<u32>().write(max.byte_add(i * 4).cast::<u32>().read());
    }
    this.ptr().byte_add(0x18).write(material as u8);
    this.ptr().byte_add(0x19).write(piece as u8);
    this.ptr().byte_add(0x1A).write(lighting as u8);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_COL_BOX_SET,
    HOOK_BOX_RECALC,
    HOOK_CHECK_PEDS,
    HOOK_RESET_MADE_INVISIBLE_OBJECTS,
    HOOK_TEMP_COL_MODELS_SHUTDOWN,
    HOOK_SPHERE_SET,
    HOOK_BOX_SET,
    HOOK_COL_SPHERE_SET,
    HOOK_COL_LINE_SET,
];
