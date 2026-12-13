//! Phase B natives of game functions whose 1.0 US entry cannot be hooked (fewer than five bytes before the `ret`,
//! or a bare `jmp rel32`, which sa-hook takes for a .HOODLUM stub), ported from the bytes.

use crate::bindings::{eh_vector_dtor, list_dtor, matrix_dtor};
use crate::mem::GPtr;

/// `CCranes::IsThisCarBeingTargettedByAnyCrane(CVehicle*)` (0x6F4000, cdecl): `xor al, al; ret` (false in AL).
#[crate::native(addr = 0x6F4000, conv = cdecl, name = "CCranes::IsThisCarBeingTargettedByAnyCrane")]
pub fn cranes_is_this_car_being_targetted_by_any_crane(_veh: u32) -> u8 {
    0
}

/// `CCranes::IsThisCarBeingCarriedByAnyCrane(CVehicle*)` (0x6F3FF0, cdecl): `xor al, al; ret` (false in AL). STD-14.
#[crate::native(addr = 0x6F3FF0, conv = cdecl, name = "CCranes::IsThisCarBeingCarriedByAnyCrane")]
pub fn cranes_is_this_car_being_carried_by_any_crane(_veh: u32) -> u8 {
    0
}

/// `CCamera::Get_Just_Switched_Status()` (0x50AE10, thiscall): `mov al, [ecx + 0x2A]; ret`.
#[crate::native(addr = 0x50AE10, conv = thiscall, name = "CCamera::Get_Just_Switched_Status")]
pub fn camera_get_just_switched_status(cam: crate::mem::GPtr<u8>) -> u8 {
    cam.byte_add(0x2A).read()
}

/// 0x4217B0 (catalogue: missed by Ghidra, data-code-immediate), proposed `identity cast getter` (thiscall,
/// `mov eax, ecx; ret`: returns `this`; only reference `CBike::ProcessEntityCollision`).
#[crate::native(addr = 0x4217B0, conv = thiscall, name = "(missed by ghidra: data-code-immediate)")]
pub fn identity_this_4217b0(this: crate::mem::GPtr<u8>) -> crate::mem::GPtr<u8> {
    this
}

/// `FUN_0047e050` (0x47E050), proposed `CColPoint::GetSurfaceTypeB()` (thiscall, `mov al, [ecx + 0x23]; ret`;
/// only caller `CAutomobile::ProcessCarWheelPair`).
#[crate::native(addr = 0x47E050, conv = thiscall, name = "FUN_0047e050")]
pub fn col_point_get_surface_type_b(cp: crate::mem::GPtr<u8>) -> u8 {
    cp.byte_add(0x23).read()
}

/// `CCranes::IsThisCarPickedUp(float, float, CVehicle*)` (0x6F3FD0, cdecl): `xor al, al; ret` (false in AL).
#[crate::native(addr = 0x6F3FD0, conv = cdecl, name = "CCranes::IsThisCarPickedUp")]
pub fn cranes_is_this_car_picked_up(_x: u32, _y: u32, _veh: u32) -> u8 {
    0
}

/// `CBridge::ShouldLightsBeFlashing()` (0x41BC90, cdecl): `xor al, al; ret` (false in AL).
#[crate::native(addr = 0x41BC90, conv = cdecl, name = "CBridge::ShouldLightsBeFlashing")]
pub fn bridge_should_lights_be_flashing() -> u8 {
    0
}

/// `CEntity::Teleport(CVector, bool)` (0x403E80, thiscall): `ret 0x10`.
#[crate::native(addr = 0x403E80, conv = thiscall, name = "CEntity::Teleport")]
pub fn entity_teleport(_this: GPtr<u8>, _x: u32, _y: u32, _z: u32, _reset_rotation: u32) {}

/// `CEntity::SpecialEntityPreCollisionStuff` (0x403E90, thiscall): `ret 0x18`.
#[crate::native(addr = 0x403E90, conv = thiscall, name = "CEntity::SpecialEntityPreCollisionStuff")]
pub fn entity_special_entity_pre_collision_stuff(_this: GPtr<u8>, _a: u32, _b: u32, _c: u32, _d: u32, _e: u32, _f: u32) {}

/// The element constructor `CAESoundManager::Initialise` hands the vector constructor iterator (0x5B9330,
/// thiscall): `mov eax, ecx; ret`.
#[crate::native(addr = 0x5B9330, conv = thiscall, name = "(missed by ghidra: data-code-immediate)")]
pub fn identity_this_5b9330(this: GPtr<u8>) -> GPtr<u8> {
    this
}

/// `FxEmitterPrt_c::~FxEmitterPrt_c` (0x4A94F0, thiscall): `jmp` to the empty 0x4A8DC0.
#[crate::native(addr = 0x4A94F0, conv = thiscall, name = "FxEmitterPrt_c::~FxEmitterPrt_c")]
pub fn fx_emitter_prt_dtor(_this: GPtr<u8>) {}

/// The `ProcObjectMan_c` destructor's element destructor (0x5A3080, thiscall): `jmp` to the empty 0x4A8DC0.
#[crate::native(addr = 0x5A3080, conv = thiscall, name = "(missed by ghidra: data-code-immediate)")]
pub fn empty_dtor_5a3080(_this: GPtr<u8>) {}

/// The `IKChainManager_c` constructor's element destructor (0x617860, thiscall): `jmp` to the empty 0x4A8DC0.
#[crate::native(addr = 0x617860, conv = thiscall, name = "(missed by ghidra: data-code-immediate)")]
pub fn empty_dtor_617860(_this: GPtr<u8>) {}

/// `ProcSurfaceInfo_c::~ProcSurfaceInfo_c` (0x5A2EA0, thiscall): the list at +0x3C's destructor (tail jump).
#[crate::native(addr = 0x5A2EA0, conv = thiscall, name = "ProcSurfaceInfo_c::~ProcSurfaceInfo_c")]
pub fn proc_surface_info_dtor(this: GPtr<u8>) {
    list_dtor(this.byte_add(0x3C));
}

/// The `CMatrixLink` destructor (0x54E8E0, thiscall): a tail jump to `CMatrix::~CMatrix`.
#[crate::native(addr = 0x54E8E0, conv = thiscall, name = "CMatrixLink")]
pub fn matrix_link_dtor(this: GPtr<u8>) {
    matrix_dtor(this);
}

/// `CFallingGlassPane::~CFallingGlassPane` (0x71A8C0, thiscall): a tail jump to `CMatrix::~CMatrix`.
#[crate::native(addr = 0x71A8C0, conv = thiscall, name = "CFallingGlassPane::~CFallingGlassPane")]
pub fn falling_glass_pane_dtor(this: GPtr<u8>) {
    matrix_dtor(this);
}

/// The exit-time destructor of the `CTaskSimpleClimb` scan matrix 0xC195E8 (0x8569A0): `CMatrix::~CMatrix`.
#[crate::native(addr = 0x8569A0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)")]
pub fn dtor_climb_scan_matrix() {
    matrix_dtor(crate::shared_globals::EDGE_MATRIX.ptr().cast());
}

/// `__dtor_g_c18db8` (0x856950): the eight 0x28-byte elements at 0xC18DBC go through the vector destructor
/// iterator with the empty element destructor 0x46A380 (the body of 0x6677A0, entered with ECX = 0xC18DB8).
#[crate::native(addr = 0x856950, conv = cdecl, name = "__dtor_g_c18db8")]
pub fn dtor_g_c18db8() {
    eh_vector_dtor(GPtr::from_addr(0xC18DBC), 0x28, 8, 0x46A380);
}

/// This module's natives.
pub const NATIVES: &[crate::abi::NativeReg] = &[
    NATIVE_CRANES_IS_THIS_CAR_BEING_TARGETTED_BY_ANY_CRANE,
    NATIVE_CRANES_IS_THIS_CAR_BEING_CARRIED_BY_ANY_CRANE,
    NATIVE_CAMERA_GET_JUST_SWITCHED_STATUS,
    NATIVE_IDENTITY_THIS_4217B0,
    NATIVE_COL_POINT_GET_SURFACE_TYPE_B,
    NATIVE_CRANES_IS_THIS_CAR_PICKED_UP,
    NATIVE_BRIDGE_SHOULD_LIGHTS_BE_FLASHING,
    NATIVE_ENTITY_TELEPORT,
    NATIVE_ENTITY_SPECIAL_ENTITY_PRE_COLLISION_STUFF,
    NATIVE_IDENTITY_THIS_5B9330,
    NATIVE_FX_EMITTER_PRT_DTOR,
    NATIVE_EMPTY_DTOR_5A3080,
    NATIVE_EMPTY_DTOR_617860,
    NATIVE_PROC_SURFACE_INFO_DTOR,
    NATIVE_MATRIX_LINK_DTOR,
    NATIVE_FALLING_GLASS_PANE_DTOR,
    NATIVE_DTOR_CLIMB_SCAN_MATRIX,
    NATIVE_DTOR_G_C18DB8,
];
