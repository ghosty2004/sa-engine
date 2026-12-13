//! `CVehicleModelInfo` (vtable 0x85C5C8, size 0x308), its `CVehicleStructure` and `CLinkedUpgradeList`,
//! and the static helpers of `VehicleModelInfo.cpp` (PORT-STREAM, owner C).
//!
//! Source: the 1.0 US bytes (capstone over the exe; `.HOODLUM` bodies and protection chunks followed)
//! with the Ghidra decompilation and gta-reversed `Models/VehicleModelInfo.cpp` (pin 20d8d2a) as
//! reading aids; `docs/re/specs/STREAM/CVehicleModelInfo*.md` where they say so. Where they differ the
//! original is kept (see `docs/arch/stream-port.md`):
//! - `ChooseComponent`/`ChooseSecondComponent`/`ChooseComponent-Global`: the original RNG formula
//!   (`GetRandomNumberInRange<int>` 0x407180 and the inline `_ftol((rand() & 0xFFFF) / 32768 * 3)`),
//!   gr-deviations `VehicleModelInfo.cpp:344/348/363/367/1627/1632/1639` (keep-original);
//! - `SetClump` has no dirt-material pass (gr-deviations `VehicleModelInfo.cpp:242`);
//! - `LoadVehicleColours` keeps the unreset r/g/b locals and does not retry `"%d.%d %d"`
//!   (gr-deviations `VehicleModelInfo.cpp:1328`).
//!
//! RenderWare (`Rp*`/`Rw*`), CVisibilityPlugins, CTxdStore and the CRT are called through `orig!`.
//! Callbacks handed to RenderWare are the ORIGINAL addresses (their own hooks decide Rust vs original).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GameData};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::shared::{field, model_info};
use crate::views::{RwObjectNameIdAssocation, VehicleModelInfo, VehicleStructure};
use sa_core::view::{Field, View};
use sa_core::field::copy3;
use sa_core::views::{RpAtomic, RpClump, RpMaterial, RpMesh, RpMeshHeader, RwFrame, RwMatrix, RwTexture};

/// Field offsets of `CVehicleModelInfo` (gta-reversed `VehicleModelInfo.h`, checked against the bytes).
pub mod vmi {
    /// `CClumpModelInfo::m_nAnimFileIndex` / hierarchy union (+0x20)
    pub const CLUMP_ANIM: isize = 0x20;
    pub const PLATE_MATERIAL: isize = 0x24;
    pub const PLATE_TEXT: isize = 0x28;
    pub const PLATE_TYPE: isize = 0x31;
    pub const GAME_NAME: isize = 0x32;
    pub const VEHICLE_TYPE: isize = 0x3C;
    pub const WHEEL_SIZE_FRONT: isize = 0x40;
    pub const WHEEL_SIZE_REAR: isize = 0x44;
    pub const WHEEL_MODEL_INDEX: isize = 0x48;
    pub const HANDLING_ID: isize = 0x4A;
    pub const NUM_DOORS: isize = 0x4C;
    pub const VEHICLE_CLASS: isize = 0x4D;
    pub const FLAGS: isize = 0x4E;
    pub const WHEEL_UPGRADE_CLASS: isize = 0x4F;
    pub const TIMES_USED: isize = 0x50;
    pub const FRQ: isize = 0x52;
    pub const EXTRA_COMPS: isize = 0x54;
    pub const BIKE_STEER_ANGLE: isize = 0x58;
    pub const VEHICLE_STRUCT: isize = 0x5C;
    pub const DIRT_MATERIALS: isize = 0x230;
    pub const PRIMARY_COLORS: isize = 0x2B0;
    pub const SECONDARY_COLORS: isize = 0x2B8;
    pub const TERTIARY_COLORS: isize = 0x2C0;
    pub const QUATERNARY_COLORS: isize = 0x2C8;
    pub const NUM_COLOR_VARIATIONS: isize = 0x2D0;
    pub const LAST_COLOR_VARIATION: isize = 0x2D1;
    pub const CURRENT_COLORS: isize = 0x2D2;
    pub const UPGRADES: isize = 0x2D6;
    pub const REMAP_TXDS: isize = 0x2FA;
    pub const ANIM_BLOCK: isize = 0x304;
}

/// Field offsets of `CVehicleModelInfo::CVehicleStructure` (0x314).
pub mod vs {
    pub const DUMMY_POS: isize = 0x00;
    pub const UPGRADES: isize = 0xB4;
    /// `m_aUpgrades[i].m_nParentComponentId` = UPGRADES + i * 0x20 + 0x1C
    pub const UPGRADE_PARENT: isize = 0xD0;
    pub const EXTRAS: isize = 0x2F4;
    pub const NUM_EXTRAS: isize = 0x30C;
    pub const MASK_DAMAGEABLE: isize = 0x310;
}

/// `CVehicleModelInfo::CLinkedUpgradeList` (0x7C).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkedUpgradeList {
    pub upgrade1: [i16; 30],
    pub upgrade2: [i16; 30],
    pub count: u32,
}
// SAFETY: integers only.
#[allow(unsafe_code)]
unsafe impl GameData for LinkedUpgradeList {}
const _: () = assert!(core::mem::size_of::<LinkedUpgradeList>() == 0x7C);

impl LinkedUpgradeList {
    pub const ZERO: LinkedUpgradeList = LinkedUpgradeList {
        upgrade1: [0; 30],
        upgrade2: [0; 30],
        count: 0,
    };
}

/// `RpMaterialList` (RW, 0xC on 32-bit targets).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MaterialList {
    pub materials: GPtr<u8>,
    pub count: i32,
    pub space: i32,
}

sa_core::globals! {
    list GLOBALS;
    pub static STR_NULL @ 0x85BBDC: [u8; 5] = *b"null\0";
    pub static STR_REMAP @ 0x85C5C0: [u8; 6] = *b"remap\0";
    pub static STR_DAM @ 0x85C610: [u8; 5] = *b"_dam\0";
    pub static STR_OK @ 0x85C60C: [u8; 4] = *b"_ok\0";
    pub static STR_VLO @ 0x85C624: [u8; 5] = *b"_vlo\0";
    pub static STR_WINDSCREEN @ 0x85C618: [u8; 11] = *b"windscreen\0";
    pub static STR_TOPROTOR @ 0x85BF74: [u8; 9] = *b"toprotor\0";
    pub static STR_REARROTOR @ 0x85C634: [u8; 10] = *b"rearrotor\0";
    pub static STR_MOVING_ROTOR @ 0x85C1C4: [u8; 13] = *b"moving_rotor\0";
    pub static STR_MOVING_ROTOR2 @ 0x85C1A4: [u8; 14] = *b"moving_rotor2\0";
    pub static STR_BOAT_HI @ 0x85C62C: [u8; 8] = *b"boat_hi\0";
    pub static STR_PARTICLE @ 0x85C648: [u8; 9] = *b"particle\0";
    pub static STR_WHITE @ 0x85C640: [u8; 6] = *b"white\0";
    pub static STR_DEFAULT @ 0x85C658: [u8; 8] = *b"DEFAULT\0";
    pub static STR_STEREO @ 0x85BB20: [u8; 7] = *b"stereo\0";
    pub static STR_HYDRALICS @ 0x85BB28: [u8; 10] = *b"hydralics\0";
    pub static STR_END @ 0x8671EC: [u8; 4] = *b"end\0";
    pub static STR_WHEEL @ 0x869650: [u8; 6] = *b"wheel\0";
    pub static STR_MODS @ 0x869658: [u8; 5] = *b"mods\0";
    pub static STR_LINK @ 0x869660: [u8; 5] = *b"link\0";
    pub static STR_DATA_CARMODS_DAT @ 0x869668: [u8; 17] = *b"DATA\\CARMODS.DAT\0";
    pub static FMT_D_D_D @ 0x869718: [u8; 9] = *b"%d %d %d\0";
    pub static STR_DATA_CARCOLS_DAT @ 0x869724: [u8; 17] = *b"DATA\\CARCOLS.DAT\0";
    pub static STR_VEHICLE @ 0x86982C: [u8; 8] = *b"vehicle\0";
    pub static STR_VEHICLESTRUCT @ 0x869A9C: [u8; 14] = *b"VehicleStruct\0";
    pub static STR_VEHICLELIGHTSON128 @ 0x869AAC: [u8; 19] = *b"vehiclelightson128\0";
    pub static STR_VEHICLELIGHTS128 @ 0x869AC0: [u8; 17] = *b"vehiclelights128\0";
    pub static STR_MODELS_GENERIC_VEHICLE_TXD @ 0x869AD4: [u8; 27] = *b"MODELS\\GENERIC\\VEHICLE.TXD\0";
    /// `CVehicleModelInfo::ms_linkedUpgrades`
    pub static LINKED_UPGRADES @ 0xB4E6D8: LinkedUpgradeList = LinkedUpgradeList::ZERO;
    /// `CVehicleModelInfo::ms_vehicleDescs` (RwObjectNameIdAssocation* per vehicle type)
    pub static VEHICLE_DESCS @ 0x8A7740: [u32; 12] = [
        0x8A6468, 0x8A6B80, 0x8A6D90, 0x8A6978, 0x8A6750, 0x8A6F80, 0x8A7068, 0x8A71B8, 0x8A7218,
        0x8A7270, 0x8A73D0, 0x8A7530,
    ];
    /// `CVehicleModelInfo::ms_wheelFrameIDs`
    pub static WHEEL_FRAME_IDS @ 0x8A7770: [i32; 4] = [5, 7, 2, 4];
    /// `CVehicleModelInfo::ms_compsToUse`
    pub static COMPS_TO_USE @ 0x8A6458: [i8; 2] = [-2, -2];
    /// `gLightSurfProps` (ambient, specular, diffuse)
    pub static LIGHT_SURF_PROPS @ 0x8A645C: [f32; 3] = [16.0, 0.0, 0.0];
    /// `CVehicleModelInfo` env-map coefficient (0.25f) used by SetEnvironmentMapCB
    pub static ENV_MAP_COEFF @ 0x8A7780: f32 = 0.25;
    /// 1.15f, used by PreprocessHierarchy (wheel-frame scale)
    pub static WHEEL_SCALE @ 0x8A7784: f32 = 1.15;
    /// `gRestoreEntries` (address, value) pairs, terminated by a null address
    pub static RESTORE_ENTRIES @ 0xB4DBE8: [u32; 512] = [0; 512];
    /// `ms_lightsOn`
    pub static LIGHTS_ON @ 0xB4E3E8: [u8; 4] = [0; 4];
    /// `gpWhiteTexture`
    pub static WHITE_TEXTURE @ 0xB4E3EC: GPtr<u8> = GPtr::NULL;
    /// `ms_currentCol`
    pub static CURRENT_COL @ 0xB4E3F0: [u8; 4] = [0; 4];
    /// `ms_upgradeWheels[4][15]`
    pub static UPGRADE_WHEELS @ 0xB4E3F8: [i16; 60] = [0; 60];
    /// `ms_numWheelUpgrades`
    pub static NUM_WHEEL_UPGRADES @ 0xB4E470: [i16; 4] = [0; 4];
    /// `ms_compsUsed`
    pub static COMPS_USED @ 0xB4E478: [i8; 2] = [0; 2];
    /// `ms_pRemapTexture`
    pub static REMAP_TEXTURE @ 0xB4E47C: GPtr<u8> = GPtr::NULL;
    /// `ms_vehicleColourTable` (CRGBA x 128)
    pub static VEHICLE_COLOUR_TABLE @ 0xB4E480: [u32; 128] = [0; 128];
    /// `vehicleTxd`
    pub static VEHICLE_TXD @ 0xB4E688: GPtr<u8> = GPtr::NULL;
    /// `ms_pLightsTexture`
    pub static LIGHTS_TEXTURE @ 0xB4E68C: GPtr<u8> = GPtr::NULL;
    /// `ms_pLightsOnTexture`
    pub static LIGHTS_ON_TEXTURE @ 0xB4E690: GPtr<u8> = GPtr::NULL;
    /// `SavedTextureFindCallback`
    pub static SAVED_TEXTURE_FIND_CALLBACK @ 0xB4E6A0: u32 = 0;
    /// `carFrame` (env-map frame)
    pub static CAR_FRAME @ 0xB4E6B8: GPtr<u8> = GPtr::NULL;
    /// cleared by ShutdownEnvironmentMaps (gr: unnamed)
    pub static ENV_MAP_UNK_B4E6BC @ 0xB4E6BC: u8 = 0;
    /// Protection chunk 0x406413 of UseCommonVehicleTexDicationary: `rol [0x1560810], cl=[0x71A0E2]`
    /// = 0x4C7510 (FindTextureCB); the second operand is [`PROT_FINDTEX_B`].
    pub static PROT_FINDTEX_A @ 0x1560810: u32 = 0x8EA2_0009;
    // foreign (owner: CWeather, not ported)
    /// `CWeather::NewWeatherType`
    pub static NEW_WEATHER_TYPE @ 0xC8131C: i16 = 0;
    /// `CWeather::OldWeatherType`
    pub static OLD_WEATHER_TYPE @ 0xC81320: i16 = 0;
}

/// Handling flags of handling id `h` (`mod_HandlingManager.m_aVehicleHandling[h].m_nHandlingFlags`,
/// 0xC2B9DC + h * 0xE0 + 0xCC).
fn handling_flags(h: u8) -> u32 {
    GPtr::<u32>::from_addr(0xC2B9DC + h as usize * 0xE0 + 0xCC).read()
}

/// `CCheat::m_aCheatsActive[]` bytes used by ChooseVehicleColour (0x969150 pink cars, 0x969151 black cars).
fn cheat(addr: usize) -> bool {
    GPtr::<u8>::from_addr(addr).read() != 0
}

/// Original string literals and callback addresses.
pub mod lit {
    // CVisibilityPlugins render callbacks
    pub const RENDER_VEHICLE_HI_DETAIL_CB: u32 = 0x733240;
    pub const RENDER_VEHICLE_HI_DETAIL_ALPHA_CB: u32 = 0x733F80;
    pub const RENDER_VEHICLE_REALLY_LOW_DETAIL_CB: u32 = 0x7331E0;
    pub const RENDER_HELI_ROTOR_ALPHA_CB: u32 = 0x7340B0;
    pub const RENDER_HELI_TAIL_ROTOR_ALPHA_CB: u32 = 0x734170;
    pub const RENDER_VEHICLE_REALLY_LOW_DETAIL_CB_BIG_VEHICLE: u32 = 0x732820;
    pub const RENDER_VEHICLE_HI_DETAIL_CB_BIG_VEHICLE: u32 = 0x733420;
    pub const RENDER_VEHICLE_HI_DETAIL_ALPHA_CB_BIG_VEHICLE: u32 = 0x734370;
    pub const RENDER_VEHICLE_LO_DETAIL_CB_BOAT: u32 = 0x7334F0;
    pub const RENDER_VEHICLE_HI_DETAIL_ALPHA_CB_BOAT: u32 = 0x7344A0;
    pub const RENDER_VEHICLE_HI_DETAIL_CB_BOAT: u32 = 0x733550;
    pub const RENDER_TRAIN_HI_DETAIL_CB: u32 = 0x733330;
    pub const RENDER_TRAIN_HI_DETAIL_ALPHA_CB: u32 = 0x734240;
    pub const RENDER_WHEEL_ATOMIC_CB: u32 = 0x7323C0;
    pub const ATOMIC_DEFAULT_RENDER_CB: u32 = 0x7491C0;
    // our own callbacks (original addresses)
    pub const HAS_ALPHA_MATERIAL_CB: u32 = 0x4C77C0;
    pub const SET_ATOMIC_RENDERER_CB: u32 = 0x4C77E0;
    pub const SET_ATOMIC_RENDERER_CB_REAL_HELI: u32 = 0x4C7870;
    pub const SET_ATOMIC_RENDERER_CB_PLANE: u32 = 0x4C7930;
    pub const SET_ATOMIC_RENDERER_CB_BOAT: u32 = 0x4C79A0;
    pub const SET_ATOMIC_RENDERER_CB_TRAIN: u32 = 0x4C7AA0;
    pub const SET_ATOMIC_FLAG_CB: u32 = 0x4C7B90;
    pub const GET_OK_AND_DAMAGED_ATOMIC_CB: u32 = 0x4C7BD0;
    pub const MOVE_OBJECTS_CB: u32 = 0x4C7700;
    pub const REMOVE_WINDOW_ALPHA_CB: u32 = 0x4C83B0;
    pub const SET_EDITABLE_MATERIALS_CB_MAT: u32 = 0x4C8220;
    pub const SET_EDITABLE_MATERIALS_CB_ATOMIC: u32 = 0x4C83E0;
    pub const SET_ENVIRONMENT_MAP_CB: u32 = 0x4C8840;
    pub const SET_ENV_MAP_COEFF_CB: u32 = 0x4C88B0;
    pub const STORE_ATOMIC_USED_MATERIALS_CB: u32 = 0x4C8B60;
    pub const COLLAPSE_FRAMES_CB: u32 = 0x4C8E30;
    pub const SET_ENVIRONMENT_MAP_ATOMIC_CB: u32 = 0x4C9410;
    pub const SET_ENV_MAP_COEFF_ATOMIC_CB: u32 = 0x4C9430;
    pub const FIND_TEXTURE_CB: u32 = 0x4C7510;
    pub const FIND_FRAME_FROM_NAME_WITHOUT_ID_CB: u32 = 0x4C52F0;
    pub const FIND_FRAME_FROM_ID_CB: u32 = 0x4C5350;
}

/// Calls into other (possibly original) functions.
pub mod call {
    use super::*;
    pub use sa_core::bindings::find_txd_slot;
    pub use sa_core::bindings::frame_for_all_objects as rw_frame_for_all_objects;
    pub use sa_core::bindings::get_animation_block_index;
    pub use crate::bindings::get_atomic_id;
    pub use crate::bindings::get_first_object;
    pub use crate::bindings::get_model_info_min_max;
    pub use sa_core::bindings::rp_clump_add_atomic;
    pub use crate::bindings::rp_clump_remove_atomic;
    pub use sa_core::bindings::rp_material_set_texture;
    pub use sa_core::bindings::rw_frame_add_child;
    pub use sa_core::bindings::rw_texture_destroy;
    pub use sa_core::bindings::rw_texture_read;
    pub use crate::bindings::set_atomic_render_callback;
    pub use crate::bindings::strstr;
    pub use sa_core::bindings::crt_free_8214bd as free;
    pub use sa_core::bindings::crt_strncpy as strncpy;
    pub use sa_core::bindings::frame_get_ltm as rw_frame_get_ltm;
    pub use sa_core::bindings::get_current_time_in_cycles;
    pub use sa_core::bindings::get_cycles_per_millisecond;
    pub use sa_core::bindings::get_frame_hierarchy_id;
    pub use sa_core::bindings::get_frame_node_name;
    pub use sa_core::bindings::get_model_info as get_model_info_full;
    pub use sa_core::bindings::read_line;
    pub use sa_core::bindings::rp_atomic_clone;
    pub use sa_core::bindings::rp_atomic_set_frame;
    pub use sa_core::bindings::rw_frame_create;
    pub use sa_core::bindings::rw_frame_destroy;
    pub use sa_core::bindings::rw_frame_update_objects;
    pub use sa_core::bindings::rw_matrix_create;
    pub use sa_core::bindings::rw_matrix_destroy;
    pub use sa_core::bindings::rw_tex_dictionary_find_named_texture;
    pub use sa_core::bindings::rw_tex_dictionary_get_current;
    pub use sa_core::bindings::rw_v3d_transform_points;
    pub use sa_core::bindings::stricmp;
    pub use sa_core::bindings::strncmp;
    pub use sa_core::bindings::strtok;
    pub use crate::bindings::get_frame_from_id;
    pub use crate::bindings::lock_scratch_pad;
    pub use crate::bindings::matfx_get_effects as rp_mat_fx_material_get_effects;
    pub use crate::bindings::release_scratch_pad;
    pub use crate::bindings::rw_texture_set_find_call_back;
    pub use sa_core::bindings::find_player_vehicle;
    pub use sa_core::bindings::frame_for_all_children as rw_frame_for_all_children;
    pub use sa_core::bindings::general_random_int_in_range as get_random_number_in_range;
    pub use crate::bindings::load_line;
    pub use sa_core::bindings::material_list_append_call as rp_material_list_append_material;
    pub use sa_core::bindings::material_list_deinitialize as rp_material_list_deinitialize;
    pub use crate::bindings::pop_current_txd;
    pub use crate::bindings::push_current_txd;
    pub use sa_core::bindings::quaternion_set;
    pub use sa_core::bindings::rp_clump_for_all_atomics;
    pub use sa_core::bindings::rp_geometry_for_all_materials;
    pub use sa_core::bindings::rp_mat_fx_material_set_effects;
    pub use sa_core::bindings::rw_matrix_rotate;
    pub use sa_core::bindings::rw_matrix_transform;
    pub use crate::bindings::set_current_txd;
    pub use sa_core::bindings::crt_new as operator_new;
    pub use sa_core::bindings::fclose;
    pub use sa_core::bindings::fopen;
    pub use sa_core::bindings::memory_malloc as malloc;
    pub use crate::bindings::clump_delete_rw_object;
    pub use crate::bindings::clump_init;
    pub use crate::bindings::clump_set_clump;
    pub use crate::bindings::clump_set_frame_ids;
    orig! {
        /// RwTextureGetFindCallBack (0x7F34F0)
        pub fn rw_texture_get_find_call_back() -> u32 = cdecl 0x7F34F0 => unported;
        /// RwFrameRemoveChild (0x7F0CD0)
        pub fn rw_frame_remove_child(frame: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F0CD0 => unported;
        /// RpMatFXMaterialSetEnvMapFrame (0x8125B0)
        pub fn rp_mat_fx_material_set_env_map_frame(mat: GPtr<u8>, frame: GPtr<u8>) -> GPtr<u8> = cdecl 0x8125B0 => unported;
        /// RpMatFXMaterialSetEnvMapCoefficient (0x812680)
        pub fn rp_mat_fx_material_set_env_map_coefficient(mat: GPtr<u8>, coef: f32) -> GPtr<u8> = cdecl 0x812680 => unported;
        /// CVisibilityPlugins::SetAtomicFlag (0x7322B0)
        pub fn set_atomic_flag(atomic: GPtr<u8>, flag: u32) = cdecl 0x7322B0 => unported;
        /// CVisibilityPlugins::ClearAtomicFlag (0x732310)
        pub fn clear_atomic_flag(atomic: GPtr<u8>, flag: u32) = cdecl 0x732310 => unported;
        /// CVisibilityPlugins::ClearClumpForAllAtomicsFlag (0x732350)
        pub fn clear_clump_for_all_atomics_flag(clump: GPtr<u8>, flag: u32) = cdecl 0x732350 => unported;
        /// CClumpModelInfo::CreateInstance (0x4C5140)
        pub fn clump_create_instance(mi: GPtr<u8>) -> GPtr<u8> = thiscall 0x4C5140 => unported;
        /// CCustomCarPlateMgr::GeneratePlateText (0x6FD5B0)
        pub fn generate_plate_text(buf: GPtr<u8>, len: i32) -> u8 = cdecl 0x6FD5B0 => unported;
        /// CCustomCarPlateMgr::SetupClump (0x6FE0F0)
        pub fn plate_setup_clump(clump: GPtr<u8>, text: GPtr<u8>, ty: u8) -> GPtr<u8> = cdecl 0x6FE0F0 => unported;
        /// CCarFXRenderer::CustomCarPipeClumpSetup (0x5D5B40)
        pub fn custom_car_pipe_clump_setup(clump: GPtr<u8>) -> u8 = cdecl 0x5D5B40 => unported;
        /// CMemoryMgr::InitScratchPad (0x72F480)
        pub fn init_scratch_pad() = cdecl 0x72F480 => unported;
        /// CPool<CVehicleStructure>::New via CVehicleStructure::operator new (0x4C9570)
        pub fn vehicle_structure_new(size: u32) -> GPtr<u8> = cdecl 0x4C9570 => crate::modelinfo::vehicle::vehicle_structure_operator_new;
        /// CVehicleStructure::CVehicleStructure (0x4C8D60)
        pub fn vehicle_structure_ctor(s: GPtr<u8>) -> GPtr<u8> = thiscall 0x4C8D60 => super::vehicle_structure_ctor;
        /// CRT `isdigit` (0x822789)
        pub fn isdigit(c: i32) -> i32 = cdecl 0x822789 => unported;
    }
}
use call::*;

use sa_core::field::p8 as s;
fn rd8(p: GPtr<u8>, off: isize) -> u8 {
    field::<u8, u8>(p, off).read()
}
fn wr8(p: GPtr<u8>, off: isize, v: u8) {
    field::<u8, u8>(p, off).write(v)
}
fn rd16(p: GPtr<u8>, off: isize) -> i16 {
    field::<i16, u8>(p, off).read()
}
fn wr16(p: GPtr<u8>, off: isize, v: i16) {
    field::<i16, u8>(p, off).write(v)
}
use sa_core::field::rd32;
fn wr32(p: GPtr<u8>, off: isize, v: u32) {
    field::<u32, u8>(p, off).write(v)
}
fn rdp(p: GPtr<u8>, off: isize) -> GPtr<u8> {
    field::<GPtr<u8>, u8>(p, off).read()
}

/// `repe cmpsb` with `ecx = lit.len()` (the literal includes its NUL): equal iff the first `len`
/// bytes match, comparing byte by byte and stopping at the first difference.
fn cmpsb_eq(p: GPtr<u8>, lit: &[u8]) -> bool {
    for (k, b) in lit.iter().enumerate() {
        if rd8(p, k as isize) != *b {
            return false;
        }
    }
    true
}

use sa_math::fpu::ftol32 as ftol;

// ------------------------------------------------------------------------------- the class ---

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::~CVehicleModelInfo` (0x4C5920): only the final vptr store (0x85BB9C).
    #[hook(addr = 0x4C5920, conv = thiscall, name = "CVehicleModelInfo::~CVehicleModelInfo", expect = "C7 01 9C BB 85 00", this = "CVehicleModelInfo")]
    pub fn destructor(self) {
        self.vtable().write(0x85BB9C);
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetNumDoors` (0x4C73C0): `movsx` of the byte at +0x4C.
    #[hook(addr = 0x4C73C0, conv = thiscall, name = "CVehicleModelInfo::GetNumDoors", expect = "0F BE 41 4C C3", this = "CVehicleModelInfo")]
    pub fn get_num_doors(self) -> i32 {
        self.num_doors().read() as i8 as i32
    }
}

/// `CLinkedUpgradeList::AddUpgradeLink` (0x4C74B0, `ret 8`): no bounds check.
#[hook(addr = 0x4C74B0, conv = thiscall, name = "CLinkedUpgradeList::AddUpgradeLink", expect = "8B 41 78 66 8B 54 24 04")]
pub fn add_upgrade_link(list: GPtr<u8>, u1: i16, u2: i16) {
    let list = crate::views::LinkedUpgradeList::from(list);
    list.upgrade1().at(list.links_count().read() as usize).write(u1);
    list.upgrade2().at(list.links_count().read() as usize).write(u2);
    list.links_count().update(|n| n.wrapping_add(1));
}

/// `CLinkedUpgradeList::FindOtherUpgrade` (0x4C74D0, `ret 4`): searches from the last link down; the
/// result is in AX, the upper half of EAX holds the upper half of the loop index (0 for every real
/// list); not found: `or ax, 0xFFFF` over the index 0.
#[hook(addr = 0x4C74D0, conv = thiscall, name = "CLinkedUpgradeList::FindOtherUpgrade", expect = "8B 41 78 85 C0")]
pub fn find_other_upgrade(list: GPtr<u8>, upgrade: i16) -> u32 {
    let list = crate::views::LinkedUpgradeList::from(list);
    let mut i = list.links_count().read();
    while i != 0 {
        i = i.wrapping_sub(1);
        let (first, second) = (list.upgrade1().at(i as usize), list.upgrade2().at(i as usize));
        if first.read() == upgrade {
            return (i & 0xFFFF_0000) | second.read() as u16 as u32;
        }
        if second.read() == upgrade {
            return (i & 0xFFFF_0000) | first.read() as u16 as u32;
        }
    }
    0xFFFF
}

/// `CVehicleModelInfo::GetModelType` (0x4C7650): `mov al, 6; ret` (too short to hook).
#[sa_core::native(addr = 0x4C7650, conv = thiscall, name = "CVehicleModelInfo::GetModelType")]
pub fn get_model_type(_mi: GPtr<u8>) -> u8 {
    6
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetAnimFileIndex` (0x4C7660).
    #[hook(addr = 0x4C7660, conv = thiscall, name = "CVehicleModelInfo::GetAnimFileIndex", expect = "8B 81 04 03 00 00", this = "CVehicleModelInfo")]
    pub fn get_anim_file_index(self) -> u32 {
        rd32(self.ptr(), vmi::ANIM_BLOCK)
    }
}

/// `CVehicleModelInfo::HasAlphaMaterialCB` (0x4C77C0): alpha != 0xFF → `*data = 1`, return null.
#[hook(addr = 0x4C77C0, conv = cdecl, name = "CVehicleModelInfo::HasAlphaMaterialCB", expect = "8B 44 24 04 80 78 07 FF")]
pub fn has_alpha_material_cb(mat: RpMaterial, data: GPtr<u8>) -> Option<RpMaterial> {
    if mat.color().alpha().read() != 0xFF {
        data.write(1);
        return None;
    }
    Some(mat)
}

/// The inline weather test of rule 2 (ONLY_WHEN_RAINING): Old/New weather type 16 or 8.
fn rule_ok(rule: u32, old: i16, new: i16) -> bool {
    rule != 2 || old == 16 || new == 16 || old == 8 || new == 8
}

/// `CVehicleModelInfo::IsValidCompRule` (0x4C7E10).
#[hook(addr = 0x4C7E10, conv = cdecl, name = "CVehicleModelInfo::IsValidCompRule", expect = "8B 44 24 04 83 E8 02")]
pub fn is_valid_comp_rule(rule: i32) -> bool {
    if rule != 2 {
        return true;
    }
    let old = OLD_WEATHER_TYPE.get();
    if old == 16 {
        return true;
    }
    let new = NEW_WEATHER_TYPE.get();
    new == 16 || old == 8 || new == 8
}

/// Pure part of `GetListOfComponentsNotUsedByRules` (weather values read once at entry).
pub fn list_of_components_not_used_by_rules(comps: u32, num_extras: i32, old: i16, new: i16, out: &mut [i32; 6]) -> i32 {
    let mut list = [0i32, 1, 2, 3, 4, 5];
    let rule_a = comps >> 12 & 0xF;
    if rule_a != 0 && rule_ok(rule_a, old, new) {
        if rule_a == 4 {
            return 0;
        }
        for sh in [0, 4, 8] {
            let c = comps >> sh & 0xF;
            if c != 0xF {
                list[c as usize] = 0xF;
            }
        }
    }
    let rule_b = comps >> 28;
    if rule_b != 0 && rule_ok(rule_b, old, new) {
        for sh in [16, 20, 24] {
            let c = comps >> sh & 0xF;
            if c != 0xF {
                list[c as usize] = 0xF;
            }
        }
    }
    let mut n = 0;
    let mut i = 0;
    while i < num_extras {
        if list[i as usize] != 0xF {
            out[n as usize] = i;
            n += 1;
        }
        i += 1;
    }
    n
}

/// `CVehicleModelInfo::GetListOfComponentsNotUsedByRules` (0x4C7E50, cdecl). Components 0..14 index a
/// 6-entry stack array without a bounds check in the original; values 6..14 never occur in the data.
#[hook(addr = 0x4C7E50, conv = cdecl, name = "CVehicleModelInfo::GetListOfComponentsNotUsedByRules", expect = "83 EC 18 8B 54 24 1C")]
pub fn get_list_of_components_not_used_by_rules(comps: u32, num_extras: i32, out: GPtr<i32>) -> i32 {
    let new = NEW_WEATHER_TYPE.get();
    let old = OLD_WEATHER_TYPE.get();
    let mut tmp = [0i32; 6];
    let n = list_of_components_not_used_by_rules(comps, num_extras, old, new, &mut tmp);
    for (k, v) in tmp.iter().enumerate().take(n.max(0) as usize) {
        out.wrapping_index(k as i32).write(*v);
    }
    n
}

/// `CVehicleModelInfo::CountCompsInRule` (0x4C7F80): nibbles != 0xF, arithmetic shift.
#[hook(addr = 0x4C7F80, conv = cdecl, name = "CVehicleModelInfo::CountCompsInRule", expect = "8B 4C 24 04 33 C0")]
pub fn count_comps_in_rule(comps: i32) -> i32 {
    let (mut c, mut n) = (comps, 0);
    while c != 0 {
        if c & 0xF != 0xF {
            n += 1;
        }
        c >>= 4;
    }
    n
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::IsUpgradeAvailable` (0x4C8200, `ret 4`): parent component id >= 0.
    #[hook(addr = 0x4C8200, conv = thiscall, name = "CVehicleModelInfo::IsUpgradeAvailable", expect = "8B 44 24 04 8B 49 5C", this = "CVehicleModelInfo")]
    pub fn is_upgrade_available(self, upgrade: i32) -> bool {
        let st = self.vehicle_struct().get();
        st.upgrades().at(upgrade as usize).parent_component_id().read() >= 0
    }
}

/// Appends `(addr, value)` to the restore list (`*cursor` advances by 8).
fn push_restore(cursor: GPtr<GPtr<u8>>, addr: GPtr<u8>, value: u32) {
    let c = cursor.read();
    c.cast::<GPtr<u8>>().write(addr);
    let c = cursor.read().byte_add(4);
    cursor.write(c);
    c.cast::<u32>().write(value);
    cursor.write(cursor.read().byte_add(4));
}

/// `CVehicleModelInfo::SetEditableMaterialsCB(RpMaterial*, void*)` (0x4C8220): remap texture,
/// light textures/surface props and the four editable body colours; every change is recorded in the
/// restore list `*data` first.
#[hook(addr = 0x4C8220, conv = cdecl, name = "CVehicleModelInfo::SetEditableMaterialsCB-RpMaterial", expect = "8B 44 24 04 8B 0D 7C E4 B4 00")]
pub fn set_editable_materials_cb_material(mat: RpMaterial, data: GPtr<GPtr<u8>>) -> RpMaterial {
    let color = mat.color();
    let rgb = color.whole::<u32>().read() & 0xFF_FFFF;
    if !REMAP_TEXTURE.get().is_null()
        && let Some(tex) = mat.texture().read()
        && tex.name().ptr().read() == b'#'
    {
        push_restore(data, mat.texture().ptr(), Field::<u32>::at(mat.texture().ptr()).read());
        mat.texture().write(REMAP_TEXTURE.get().into());
    }
    if mat.texture().read() == LIGHTS_TEXTURE.get() {
        let light: i32 = match rgb {
            0x00AFFF => 0,
            0xC8FF00 => 1,
            0x00FFB9 => 2,
            0x003CFF => 3,
            _ => -1,
        };
        push_restore(data, color.ptr(), color.whole::<u32>().read());
        color.whole::<u32>().update(|c| c | 0xFF_FFFF);
        if light != -1 && LIGHTS_ON.get()[light as usize] != 0 {
            push_restore(data, mat.texture().ptr(), Field::<u32>::at(mat.texture().ptr()).read());
            let surf = mat.surface_props();
            push_restore(data, surf.ptr(), surf.whole::<u32>().read());
            mat.texture().write(LIGHTS_ON_TEXTURE.get().into());
            let p = LIGHT_SURF_PROPS.get();
            surf.ambient().write(p[0]);
            surf.specular().write(p[1]);
            surf.diffuse().write(p[2]);
        }
    } else {
        let idx = match rgb {
            0x00FF3C => 0,
            0xAF00FF => 1,
            0xFFFF00 => 2,
            0xFF00FF => 3,
            _ => return mat,
        };
        let col = CURRENT_COL.get()[idx] as usize;
        push_restore(data, color.ptr(), color.whole::<u32>().read());
        let t = VEHICLE_COLOUR_TABLE.ptr().cast::<u8>().byte_add(col as isize * 4);
        color.red().write(t.read());
        color.green().write(t.byte_add(1).read());
        color.blue().write(t.byte_add(2).read());
    }
    mat
}

/// `CVehicleModelInfo::RemoveWindowAlphaCB` (0x4C83B0): alpha < 0xFF (unsigned) → record and clear
/// the whole colour dword. Returns the material in EAX (unchanged register).
#[hook(addr = 0x4C83B0, conv = cdecl, name = "CVehicleModelInfo::RemoveWindowAlphaCB", expect = "8B 44 24 04 80 78 07 FF")]
pub fn remove_window_alpha_cb(mat: RpMaterial, data: GPtr<GPtr<u8>>) -> RpMaterial {
    let color = mat.color();
    if color.alpha().read() < 0xFF {
        push_restore(data, color.ptr(), color.whole::<u32>().read());
        color.whole::<u32>().write(0);
    }
    mat
}

/// `CVehicleModelInfo::ResetEditableMaterials` (0x4C8460, cdecl; the clump argument is unused): writes
/// every recorded value back, walking `gRestoreEntries` until a null address.
#[hook(addr = 0x4C8460, conv = cdecl, name = "CVehicleModelInfo::ResetEditableMaterials", expect = "8B 0D E8 DB B4 00")]
pub fn reset_editable_materials(_clump: GPtr<u8>) {
    let base = RESTORE_ENTRIES.ptr().cast::<u32>();
    let mut k = 0;
    let mut addr = base.read();
    while addr != 0 {
        let v = base.wrapping_index(k + 1).read();
        GPtr::<u32>::from_addr(addr as usize).write(v);
        k += 2;
        addr = base.wrapping_index(k).read();
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetVehicleColour` (0x4C84B0, `ret 0x10`): `ms_currentCol` and the four
    /// current colours of the model (store order of the original: [2], [0], [3], [1], +0x2D2, +0x2D5,
    /// +0x2D3, +0x2D4).
    #[hook(addr = 0x4C84B0, conv = thiscall, name = "CVehicleModelInfo::SetVehicleColour", expect = "8A 44 24 04 8A 54 24 08", this = "CVehicleModelInfo")]
    pub fn set_vehicle_colour(self, prim: u8, sec: u8, tert: u8, quat: u8) {
        let c = CURRENT_COL.ptr().cast::<u8>();
        c.wrapping_index(2).write(tert);
        c.wrapping_index(0).write(prim);
        c.wrapping_index(3).write(quat);
        c.wrapping_index(1).write(sec);
        self.current_primary_color().write(prim);
        self.current_quaternary_color().write(quat);
        self.current_secondary_color().write(sec);
        self.current_tertiary_color().write(tert);
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetNumRemaps` (0x4C86B0).
    #[hook(addr = 0x4C86B0, conv = thiscall, name = "CVehicleModelInfo::GetNumRemaps", expect = "81 C1 FA 02 00 00", this = "CVehicleModelInfo")]
    pub fn get_num_remaps(self) -> i32 {
        let mut n = 0;
        while rd16(self.ptr(), vmi::REMAP_TXDS + 2 * n as isize) != -1 && n < 4 {
            n += 1;
        }
        n
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::AddRemap` (0x4C86D0, `ret 4`): no capacity check (the 5th goes to +0x302).
    #[hook(addr = 0x4C86D0, conv = thiscall, name = "CVehicleModelInfo::AddRemap", expect = "8D 91 FA 02 00 00", this = "CVehicleModelInfo")]
    pub fn add_remap(self, txd: i16) {
        let n = self.get_num_remaps_port();
        wr16(self.ptr(), vmi::REMAP_TXDS + 2 * n as isize, txd);
    }
}

/// `CVehicleModelInfo::AddWheelUpgrade` (0x4C8700).
#[hook(addr = 0x4C8700, conv = cdecl, name = "CVehicleModelInfo::AddWheelUpgrade", expect = "8B 44 24 04 8B D0")]
pub fn add_wheel_upgrade(set: i32, model: i16) {
    let num = NUM_WHEEL_UPGRADES.ptr().cast::<i16>().wrapping_index(set);
    let n = num.read();
    UPGRADE_WHEELS
        .ptr()
        .cast::<i16>()
        .wrapping_index(set.wrapping_mul(15).wrapping_add(n as i32))
        .write(model);
    num.write(n.wrapping_add(1));
}

/// `CVehicleModelInfo::GetNumWheelUpgrades` (0x4C8740).
#[hook(addr = 0x4C8740, conv = cdecl, name = "CVehicleModelInfo::GetNumWheelUpgrades", expect = "8B 44 24 04 0F BF 04 45 70 E4 B4 00")]
pub fn get_num_wheel_upgrades(set: i32) -> i32 {
    NUM_WHEEL_UPGRADES.ptr().cast::<i16>().wrapping_index(set).read() as i32
}

/// `CVehicleModelInfo::GetWheelUpgrade` (0x4C8750).
#[hook(addr = 0x4C8750, conv = cdecl, name = "CVehicleModelInfo::GetWheelUpgrade", expect = "8B 44 24 04 8B 4C 24 08")]
pub fn get_wheel_upgrade(set: i32, k: i32) -> i32 {
    UPGRADE_WHEELS
        .ptr()
        .cast::<i16>()
        .wrapping_index(set.wrapping_mul(15).wrapping_add(k))
        .read() as i32
}

/// `CVehicleModelInfo::DeleteVehicleColourTextures` (0x4C8770): empty (`ret`, too short to hook).
#[sa_core::native(addr = 0x4C8770, conv = cdecl, name = "CVehicleModelInfo::DeleteVehicleColourTextures")]
pub fn delete_vehicle_colour_textures() {}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetCustomCarPlateText` (0x4C8970): `this + 0x28`, or null when empty.
    #[hook(addr = 0x4C8970, conv = thiscall, name = "CVehicleModelInfo::GetCustomCarPlateText", expect = "8D 41 28 8A 08", this = "CVehicleModelInfo")]
    pub fn get_custom_car_plate_text(self) -> GPtr<u8> {
        let t = self.plate_text().ptr();
        if t.read() != 0 { t } else { GPtr::NULL }
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetCustomCarPlateText` (0x4C8980, `ret 4`): `strncpy(+0x28, text, 8)`.
    #[hook(addr = 0x4C8980, conv = thiscall, name = "CVehicleModelInfo::SetCustomCarPlateText", expect = "8B 44 24 04 85 C0", this = "CVehicleModelInfo")]
    pub fn set_custom_car_plate_text(self, text: GPtr<u8>) {
        if !text.is_null() {
            strncpy(self.plate_text().ptr(), text, 8);
        } else {
            self.plate_text().ptr().write(0);
        }
    }
}

/// The front seat's entry of `CVehicleStructure::m_avDummyPos` (`DUMMY_SEAT_FRONT`).
const SEAT_FRONT_DUMMY: usize = 5;

/// Model ids hard-coded in GetMaximumNumberOfPassengersFromNumberOfDoors.
const MODEL_COACH: i32 = 0x1B5;
const MODEL_BUS: i32 = 0x1AF;

/// `CVehicleModelInfo::GetMaximumNumberOfPassengersFromNumberOfDoors` (0x4C89B0). The handling id
/// is read as a byte (`movzx [+0x4A]`); the door count of -1 / 0x197 / 0x1FC / 0x1A9 is forced to
/// 3 / 2 / 2 / 1 (model -1 still reads `ms_modelInfoPtrs[-1]` first, as the original).
#[hook(addr = 0x4C89B0, conv = cdecl, name = "CVehicleModelInfo::GetMaximumNumberOfPassengersFromNumberOfDoors", expect = "83 EC 0C 56 8B 74 24 14")]
pub fn get_maximum_number_of_passengers_from_number_of_doors(model: i32) -> i32 {
    let mi = VehicleModelInfo::from(model_info(model).cast::<u8>());
    let flags_of = || handling_flags(mi.handling_id().read() as u8);
    let ty = mi.vehicle_type().read();
    if ty == 5 || ty == 11 {
        return 0;
    }
    let doors: u8 = if model == -1 {
        3
    } else if model == 0x197 || model == 0x1FC {
        2
    } else if model == 0x1A9 {
        1
    } else {
        let d = mi.num_doors().read();
        if d == 0 {
            if ty == 9 || ty == 10 || ty == 2 || flags_of() & 0x200 != 0 {
                let seat = mi.vehicle_struct().get().av_dummy_pos().at(SEAT_FRONT_DUMMY);
                // all zero (x87 `fcomp`, NaN unequal) → 0
                if seat.x().read() == 0.0 && seat.y().read() == 0.0 && seat.z().read() == 0.0 {
                    return 0;
                }
            } else if model == 0x1B9 || model == 0x234 {
                return 0;
            }
            return 1;
        }
        d
    };
    if flags_of() & 0x200 != 0 {
        let v = (doors as i32 - 2) / 2;
        return if v < 0 { 0 } else { v };
    }
    if model != MODEL_COACH && model != MODEL_BUS {
        return doors as i32 - 1;
    }
    8
}

/// `CVehicleModelInfo::SetupLightFlags(CVehicle*)` (0x4C8C90): `ms_lightsOn` from the vehicle's
/// light-state byte (+0x584): [1] = bit0, [0] = bit1, [3] = bit2, [2] = bit3.
#[hook(addr = 0x4C8C90, conv = cdecl, name = "CVehicleModelInfo::SetupLightFlags", expect = "8B 44 24 04 8A 88 84 05 00 00")]
pub fn setup_light_flags(vehicle: GPtr<u8>) {
    let l = LIGHTS_ON.ptr().cast::<u8>();
    l.wrapping_index(1).write(rd8(vehicle, 0x584) & 1);
    l.wrapping_index(0).write(rd8(vehicle, 0x584) >> 1 & 1);
    l.wrapping_index(3).write(rd8(vehicle, 0x584) >> 2 & 1);
    l.wrapping_index(2).write(rd8(vehicle, 0x584) >> 3 & 1);
}

/// `CVehicleModelInfo::CVehicleStructure::CVehicleStructure` (0x4C8D60): the vector constructor
/// iterator over the 18 upgrade descriptors runs no-op element ctors (0x4C73F0) and is not called;
/// then dummies = 0, parents = -1, extras = null, counters = 0 (spec CVehicleModelInfo.md).
#[hook(addr = 0x4C8D60, conv = thiscall, name = "CVehicleModelInfo::CVehicleStructure::CVehicleStructure", expect = "83 EC 0C 53 55")]
pub fn vehicle_structure_ctor(st: VehicleStructure) -> VehicleStructure {
    for dummy in st.av_dummy_pos().iter() {
        dummy.clear();
    }
    for upgrade in st.upgrades().iter() {
        upgrade.parent_component_id().write(-1);
    }
    for extra in st.extras().iter() {
        extra.write(None);
    }
    st.num_extras().write(0);
    st.mask_components_damagable().write(0);
    st
}

/// The element constructor of `CVehicleStructure`'s upgrade descriptor array (0x4C73F0, thiscall, catalogue
/// unnamed: `mov eax, ecx; ret`): returns `this`. The original `CVehicleStructure` constructor (0x4C8D60) runs it 18
/// times through the CRT's `eh vector constructor iterator`; [`vehicle_structure_ctor`] leaves it out (no effect).
/// Not hookable in phase A (3 bytes); a phase B native for any other caller (batch `boot-stream-1`, unverified).
#[sa_core::native(addr = 0x4C73F0, conv = thiscall, name = "FUN_004c73f0")]
pub fn upgrade_desc_ctor(this: GPtr<u8>) -> GPtr<u8> {
    this
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetWheelSize(bool front)` (0x6A06F0, `ret 4`, ST0).
    #[hook(addr = 0x6A06F0, conv = thiscall, name = "CVehicleModelInfo::GetWheelSize", expect = "8A 44 24 04 84 C0", this = "CVehicleModelInfo")]
    pub fn get_wheel_size(self, front: u8) -> f32 {
        if front != 0 {
            self.wheel_size_front().read()
        } else {
            self.wheel_size_rear().read()
        }
    }
}

/// `CVehicleModelInfo::FindTextureCB` (0x4C7510): vehicle TXD, then the current TXD; for "remap*"
/// names a found texture gets `name[0] = '#'`, a missing one is looked up again as "#emap...".
#[hook(addr = 0x4C7510, conv = cdecl, name = "CVehicleModelInfo::FindTextureCB", expect = "A1 88 E6 B4 00")]
pub fn find_texture_cb(name: GPtr<u8>) -> GPtr<u8> {
    let t = rw_tex_dictionary_find_named_texture(VEHICLE_TXD.get(), name);
    if !t.is_null() {
        return t;
    }
    let cur = rw_tex_dictionary_get_current();
    let t = rw_tex_dictionary_find_named_texture(cur, name);
    if strncmp(name, STR_REMAP.ptr().cast(), 5) != 0 {
        return t;
    }
    if !t.is_null() {
        wr8(t, 0x10, b'#');
        return t;
    }
    let mut buf = [0u8; 32];
    let mut k = 0;
    loop {
        let c = rd8(name, k as isize);
        buf[k] = c;
        k += 1;
        if c == 0 {
            break;
        }
    }
    buf[0] = b'#';
    let p = GPtr::from_raw(buf.as_mut_ptr());
    let cur = rw_tex_dictionary_get_current();
    rw_tex_dictionary_find_named_texture(cur, p)
}

/// The rotate count of the protection chunk 0x406413: the original dword at 0x71A0E2, i.e. code bytes of
/// `CFont::GetStringWidth`'s entry (0x71A0E0). Since PORT-HUD-3 hooks that entry, the live bytes are the
/// hook's `jmp` (sa-hook's keycells redirect the original's own read at 0x40641C to a copy), so the port
/// uses the exe's value instead of reading the patched memory.
const PROT_FINDTEX_B: u32 = 0xFFCE_75D3;

/// `CVehicleModelInfo::UseCommonVehicleTexDicationary` (0x4C75A0): saves the find callback and
/// installs FindTextureCB, whose address the original computes in the protection chunk 0x406413.
#[hook(addr = 0x4C75A0, conv = cdecl, name = "CVehicleModelInfo::UseCommonVehicleTexDicationary", expect = "E8 4B BF 32 00")]
pub fn use_common_vehicle_tex_dicationary() {
    let saved = rw_texture_get_find_call_back();
    let a = PROT_FINDTEX_A.get();
    let cb = a.rotate_left(PROT_FINDTEX_B & 31);
    SAVED_TEXTURE_FIND_CALLBACK.set(saved);
    rw_texture_set_find_call_back(cb);
}

/// `CVehicleModelInfo::StopUsingCommonVehicleTexDicationary` (0x4C75C0).
#[hook(addr = 0x4C75C0, conv = cdecl, name = "CVehicleModelInfo::StopUsingCommonVehicleTexDicationary", expect = "A1 A0 E6 B4 00")]
pub fn stop_using_common_vehicle_tex_dicationary() {
    rw_texture_set_find_call_back(SAVED_TEXTURE_FIND_CALLBACK.get());
    SAVED_TEXTURE_FIND_CALLBACK.set(0);
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetAnimFile` (0x4C7670, `ret 4`): "null" (`_stricmp`) → -1, else a copy of
    /// the name in `operator new(strlen + 1)`.
    #[hook(addr = 0x4C7670, conv = thiscall, name = "CVehicleModelInfo::SetAnimFile", expect = "56 8B 74 24 08", this = "CVehicleModelInfo")]
    pub fn set_anim_file(self, name: GPtr<u8>) {
        if stricmp(name, STR_NULL.ptr().cast()) == 0 {
            wr32(self.ptr(), vmi::ANIM_BLOCK, 0xFFFF_FFFF);
            return;
        }
        let mut len = 0;
        while rd8(name, len) != 0 {
            len += 1;
        }
        let p = operator_new(len as u32 + 1);
        self.anim_block().write(p);
        for k in 0..=len {
            wr8(p, k, rd8(name, k));
        }
    }
}

/// `CVehicleModelInfo::HideDamagedAtomicCB` (0x4C7720): "_dam" → hidden (flags byte = 0) +
/// SetAtomicFlag(2); "_ok" → SetAtomicFlag(1).
#[hook(addr = 0x4C7720, conv = cdecl, name = "CVehicleModelInfo::HideDamagedAtomicCB", expect = "56 8B 74 24 08")]
pub fn hide_damaged_atomic_cb(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let frame = atomic.frame().read().into();
    if !strstr(get_frame_node_name(frame), STR_DAM.ptr().cast()).is_null() {
        atomic.flags().write(0);
        set_atomic_flag(atomic.ptr(), 2);
        return atomic;
    }
    if !strstr(get_frame_node_name(frame), STR_OK.ptr().cast()).is_null() {
        set_atomic_flag(atomic.ptr(), 1);
    }
    atomic
}

/// `CVehicleModelInfo::HideAllComponentsAtomicCB` (0x4C7790): flags byte = `(id & data) ? 0 : 4`.
#[hook(addr = 0x4C7790, conv = cdecl, name = "CVehicleModelInfo::HideAllComponentsAtomicCB", expect = "56 8B 74 24 08")]
pub fn hide_all_components_atomic_cb(atomic: RpAtomic, data: u32) -> RpAtomic {
    let id = get_atomic_id(atomic.ptr());
    atomic.flags().write(if id & data != 0 { 0 } else { 4 });
    atomic
}

/// `CVehicleModelInfo::SetAtomicRendererCB_Heli` (0x4C7A30).
#[hook(addr = 0x4C7A30, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB_Heli", expect = "56 8B 74 24 08")]
pub fn set_atomic_renderer_cb_heli(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let name = get_frame_node_name(atomic.frame().read().into());
    if strncmp(name, STR_TOPROTOR.ptr().cast(), 8) == 0 {
        set_atomic_render_callback(atomic.ptr(), lit::RENDER_HELI_ROTOR_ALPHA_CB);
    } else if strncmp(name, STR_REARROTOR.ptr().cast(), 9) == 0 {
        set_atomic_render_callback(atomic.ptr(), lit::RENDER_HELI_TAIL_ROTOR_ALPHA_CB);
    } else {
        set_atomic_render_callback(atomic.ptr(), 0);
    }
    atomic
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetAtomicRenderCallbacks` (0x4C7B10): per vehicle type (+0x3C).
    #[hook(addr = 0x4C7B10, conv = thiscall, name = "CVehicleModelInfo::SetAtomicRenderCallbacks", expect = "8B 41 3C 83 F8 06", this = "CVehicleModelInfo")]
    pub fn set_atomic_render_callbacks(self) {
        let clump = self.rw_object().read();
        match self.vehicle_type().read() {
            6 => {
                rp_clump_for_all_atomics(clump, lit::SET_ATOMIC_RENDERER_CB_TRAIN, GPtr::<u8>::addr(GPtr::NULL) as u32);
            }
            8 | 4 => {
                rp_clump_for_all_atomics(clump, lit::SET_ATOMIC_RENDERER_CB_PLANE, GPtr::<u8>::addr(GPtr::NULL) as u32);
            }
            5 => {
                rp_clump_for_all_atomics(clump, lit::SET_ATOMIC_RENDERER_CB_BOAT, clump.addr() as u32);
            }
            3 => {
                rp_clump_for_all_atomics(clump, lit::SET_ATOMIC_RENDERER_CB_REAL_HELI, clump.addr() as u32);
            }
            _ => {
                rp_clump_for_all_atomics(clump, lit::SET_ATOMIC_RENDERER_CB, clump.addr() as u32);
            }
        }
    }
}

/// `CVehicleModelInfo::SetAtomicFlagCB` (0x4C7B90).
#[hook(addr = 0x4C7B90, conv = cdecl, name = "CVehicleModelInfo::SetAtomicFlagCB", expect = "8B 44 24 08 56")]
pub fn set_atomic_flag_cb(object: GPtr<u8>, data: u32) -> GPtr<u8> {
    set_atomic_flag(object, data);
    object
}

/// `CVehicleModelInfo::ClearAtomicFlagCB` (0x4C7BB0).
#[hook(addr = 0x4C7BB0, conv = cdecl, name = "CVehicleModelInfo::ClearAtomicFlagCB", expect = "8B 44 24 08 56")]
pub fn clear_atomic_flag_cb(object: GPtr<u8>, data: u32) -> GPtr<u8> {
    clear_atomic_flag(object, data);
    object
}

/// `CVehicleModelInfo::GetOkAndDamagedAtomicCB` (0x4C7BD0): id bit0 → data[0], else bit1 → data[1].
#[hook(addr = 0x4C7BD0, conv = cdecl, name = "CVehicleModelInfo::GetOkAndDamagedAtomicCB", expect = "56 8B 74 24 08")]
pub fn get_ok_and_damaged_atomic_cb(atomic: RpAtomic, data: GPtr<GPtr<u8>>) -> RpAtomic {
    if get_atomic_id(atomic.ptr()) & 1 != 0 {
        data.write(atomic.ptr());
        return atomic;
    }
    if get_atomic_id(atomic.ptr()) & 2 != 0 {
        data.wrapping_index(1).write(atomic.ptr());
    }
    atomic
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetVehicleComponentFlags(RwFrame*, uint32 flags)` (0x4C7C10, `ret 8`).
    #[hook(addr = 0x4C7C10, conv = thiscall, name = "CVehicleModelInfo::SetVehicleComponentFlags", expect = "53 8B 5C 24 0C", this = "CVehicleModelInfo")]
    pub fn set_vehicle_component_flags(self, frame: GPtr<u8>, flags: u32) {
        let hflags_addr = 0xC2B9DC + (self.handling_id().read() as u8) as usize * 0xE0 + 0xCC;
        let hflags = || GPtr::<u32>::from_addr(hflags_addr).read();
        let set = |f: u32| {
            rw_frame_for_all_objects(frame, lit::SET_ATOMIC_FLAG_CB, GPtr::<u8>::addr(GPtr::from_addr(f as usize)) as u32);
        };
        if flags & 0x1000 != 0 {
            set(0x80);
        }
        if flags & 0x40_0000 != 0 {
            set(0x400);
        }
        if flags & 0x4_0000 != 0 {
            set(0x2000);
        }
        if flags & 0x80 != 0 {
            set(0x10);
        } else if flags & 0x100 != 0 && (hflags() & 1 != 0 || flags & 0x60 == 0) {
            set(0x20);
        } else if flags & 0x20 != 0 {
            set(4);
        } else if flags & 0x40 != 0 {
            set(8);
        }
        if flags & 0x8000 != 0 && ((hflags() as i32) < 0 || flags & 0x6000 != 0) {
            set(0x8000);
        }
        if flags & 0x2000 != 0 {
            set(0x100);
        } else if flags & 0x4000 != 0 {
            set(0x200);
        }
        if flags & 0x400 != 0 {
            set(0x40);
        }
    }
}

/// `ChooseComponent(rule, comps)` (0x4C7FB0, the free function). Rule 4 tail-jumps into
/// `GetRandomNumberInRange(0, 5)` after overwriting its own argument slots (not reproduced: the
/// caller's argument area is dead after the call).
#[hook(addr = 0x4C7FB0, conv = cdecl, name = "CVehicleModelInfo::ChooseComponent-Global", expect = "8B 44 24 04 48")]
pub fn choose_component_global(rule: i32, comps: i32) -> i32 {
    match rule {
        1 | 2 => {
            let n = count_comps_in_rule(comps);
            let r = get_random_number_in_range(0, n);
            comps >> ((r << 2) & 31) & 0xF
        }
        3 => {
            let n = count_comps_in_rule(comps);
            let r = get_random_number_in_range(-1, n);
            if r == -1 {
                return -1;
            }
            comps >> ((r.wrapping_mul(4)) & 31) & 0xF
        }
        4 => get_random_number_in_range(0, 5),
        _ => -1,
    }
}

/// `CVehicleModelInfo::SetEditableMaterialsCB(RpAtomic*, void*)` (0x4C83E0): visible atomics only
/// (flags byte bit 2); id bit 0x1000 → RemoveWindowAlphaCB first.
#[hook(addr = 0x4C83E0, conv = cdecl, name = "CVehicleModelInfo::SetEditableMaterialsCB-RpAtomic", expect = "56 8B 74 24 08")]
pub fn set_editable_materials_cb_atomic(atomic: RpAtomic, data: GPtr<u8>) -> RpAtomic {
    if atomic.flags().read() & 4 != 0 {
        if get_atomic_id(atomic.ptr()) & 0x1000 != 0 {
            rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::REMOVE_WINDOW_ALPHA_CB, data);
        }
        rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::SET_EDITABLE_MATERIALS_CB_MAT, data);
    }
    atomic
}

/// `CVehicleModelInfo::SetEditableMaterials(RpClump*)` (0x4C8430): fills gRestoreEntries and
/// terminates it with a null address.
#[hook(addr = 0x4C8430, conv = cdecl, name = "CVehicleModelInfo::SetEditableMaterials", expect = "51 8B 4C 24 08")]
pub fn set_editable_materials(clump: GPtr<u8>) {
    let mut cursor: GPtr<u8> = RESTORE_ENTRIES.ptr().cast();
    let pc = GPtr::from_raw(&raw mut cursor);
    rp_clump_for_all_atomics(clump, lit::SET_EDITABLE_MATERIALS_CB_ATOMIC, GPtr::<u8>::addr(pc.cast()) as u32);
    cursor.cast::<u32>().write(0);
}

/// The colour pick of ChooseVehicleColour: advance the variation and copy the four colours.
fn pick_colours(mi: VehicleModelInfo, out: [GPtr<u8>; 4], shift: i32) {
    let n = mi.num_color_variations().read() as i32;
    let v = (mi.last_color_variation().read() as i32).wrapping_add(shift);
    // `cdq; idiv` (signed); n > 0 here
    let r = v.wrapping_rem(n);
    mi.last_color_variation().write(r as u8);
    out[0].write(mi.primary_colors().at(r as u8 as usize).read());
    out[1].write(mi.secondary_colors().at(mi.last_color_variation().read() as usize).read());
    out[2].write(mi.tertiary_colors().at(mi.last_color_variation().read() as usize).read());
    out[3].write(mi.quaternary_colors().at(mi.last_color_variation().read() as usize).read());
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::ChooseVehicleColour` (0x4C8500, `ret 0x14`): black-cars cheat → 0, pink-cars
    /// cheat → 0x7E; else the next variation, and once more when the player's vehicle is this model
    /// with exactly these colours.
    #[hook(addr = 0x4C8500, conv = thiscall, name = "CVehicleModelInfo::ChooseVehicleColour", expect = "53 55 56 8B F1", this = "CVehicleModelInfo")]
    pub fn choose_vehicle_colour(self, prim: GPtr<u8>, sec: GPtr<u8>, tert: GPtr<u8>, quat: GPtr<u8>, shift: i32) {
        if self.num_color_variations().read() == 0 || cheat(0x969151) {
            prim.write(0);
            sec.write(0);
            tert.write(0);
            quat.write(0);
            return;
        }
        if cheat(0x969150) {
            prim.write(0x7E);
            sec.write(0x7E);
            tert.write(0x7E);
            quat.write(0x7E);
            return;
        }
        let out = [prim, sec, tert, quat];
        pick_colours(self, out, shift);
        if self.num_color_variations().read() <= 1 {
            return;
        }
        let veh = find_player_vehicle(-1, 0);
        if veh.is_null() {
            return;
        }
        let id = rd16(veh, 0x22) as i32;
        if model_info(id).cast::<u8>() != self.ptr() {
            return;
        }
        if rd8(veh, 0x434) == prim.read()
            && rd8(veh, 0x435) == sec.read()
            && rd8(veh, 0x436) == tert.read()
            && rd8(veh, 0x437) == quat.read()
        {
            pick_colours(self, out, shift);
        }
    }
}

/// `CVehicleModelInfo::GetMatFXEffectMaterialCB` (0x4C8810).
#[hook(addr = 0x4C8810, conv = cdecl, name = "CVehicleModelInfo::GetMatFXEffectMaterialCB", expect = "56 8B 74 24 08")]
pub fn get_mat_fx_effect_material_cb(mat: GPtr<u8>, data: GPtr<i32>) -> GPtr<u8> {
    if rp_mat_fx_material_get_effects(mat) as i32 != 0 {
        data.write(rp_mat_fx_material_get_effects(mat) as i32);
        return GPtr::NULL;
    }
    mat
}

/// The coefficient of SetEnvMapCoeffCB: `(float)(uint32)data * 0.001f` (x87 PC=24: `fild`, +2^32
/// when negative, `fmul`, stored as f32 argument).
pub fn env_map_coeff_from_data(data: i32) -> f32 {
    let mut v = X87::from_i32(data);
    if data < 0 {
        v = v.fadd_m(4294967296.0);
    }
    v.fmul_m(f32::from_bits(0x3A83_126F)).to_f32()
}

/// `CVehicleModelInfo::SetEnvMapCoeffCB` (0x4C88B0).
#[hook(addr = 0x4C88B0, conv = cdecl, name = "CVehicleModelInfo::SetEnvMapCoeffCB", expect = "56 8B 74 24 08")]
pub fn set_env_map_coeff_cb(mat: GPtr<u8>, data: i32) -> GPtr<u8> {
    if rp_mat_fx_material_get_effects(mat) as i32 == 2 {
        rp_mat_fx_material_set_env_map_coefficient(mat, env_map_coeff_from_data(data));
    }
    mat
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::scalar deleting destructor` (0x4C8E10, `ret 4`).
    #[hook(addr = 0x4C8E10, conv = thiscall, name = "CVehicleModelInfo::`scalar deleting destructor'", expect = "56 8B F1 E8 08 CB FF FF", this = "CVehicleModelInfo")]
    pub fn scalar_deleting_destructor(self, flags: u8) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            free(self.ptr());
        }
        self.ptr()
    }
}

/// `CVehicleModelInfo::SetEnvironmentMapAtomicCB` (0x4C9410).
#[hook(addr = 0x4C9410, conv = cdecl, name = "CVehicleModelInfo::SetEnvironmentMapAtomicCB", expect = "8B 44 24 08 56")]
pub fn set_environment_map_atomic_cb(atomic: RpAtomic, data: GPtr<u8>) -> RpAtomic {
    rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::SET_ENVIRONMENT_MAP_CB, data);
    atomic
}

/// `CVehicleModelInfo::SetEnvMapCoeffAtomicCB` (0x4C9430).
#[hook(addr = 0x4C9430, conv = cdecl, name = "CVehicleModelInfo::SetEnvMapCoeffAtomicCB", expect = "8B 44 24 08 56")]
pub fn set_env_map_coeff_atomic_cb(atomic: RpAtomic, data: GPtr<u8>) -> RpAtomic {
    rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::SET_ENV_MAP_COEFF_CB, data);
    atomic
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::DisableEnvMap` (0x4C97E0).
    #[hook(addr = 0x4C97E0, conv = thiscall, name = "CVehicleModelInfo::DisableEnvMap", expect = "8B 41 1C 85 C0", this = "CVehicleModelInfo")]
    pub fn disable_env_map(self) {
        let clump = self.rw_object().read();
        if !clump.is_null() {
            rp_clump_for_all_atomics(clump, lit::SET_ENVIRONMENT_MAP_ATOMIC_CB, GPtr::<u8>::addr(GPtr::from_addr(0xFFFF)) as u32);
        }
    }
}

/// CRT `floor` (0x8219F0) of a double: exact.
pub fn floor_f64(d: f64) -> f64 {
    if d.is_nan() || d.abs() >= 4503599627370496.0 {
        return d;
    }
    let t = d as i64 as f64;
    let t = if t > d { t - 1.0 } else { t };
    // keep the sign of a zero result as `floor` does (-0.0 stays -0.0; (-0.5) -> -1.0)
    if t == 0.0 && d.is_sign_negative() { -0.0 } else { t }
}

/// The integer of SetEnvMapCoeff: `_ftol(floor((double)(coeff * 1000.0f)))` (the product under
/// x87 PC=24, stored as a double for the CRT `floor`).
pub fn env_map_coeff_to_int(coeff: f32) -> i32 {
    let d = X87::from_f32(coeff).fmul_m(1000.0).to_f64();
    ftol(X87::from_f64_exact(floor_f64(d)))
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetEnvMapCoeff(float)` (0x4C9800, `ret 4`): `floor` + `_ftol` run before the
    /// clump test.
    #[hook(addr = 0x4C9800, conv = thiscall, name = "CVehicleModelInfo::SetEnvMapCoeff", expect = "D9 44 24 04 56", this = "CVehicleModelInfo")]
    pub fn set_env_map_coeff(self, coeff: f32) {
        let v = env_map_coeff_to_int(coeff);
        let clump = self.rw_object().read();
        if !clump.is_null() {
            rp_clump_for_all_atomics(clump, lit::SET_ENV_MAP_COEFF_ATOMIC_CB, GPtr::<u8>::addr(GPtr::from_addr(v as u32 as usize)) as u32);
        }
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::Init` (0x4C7630): CClumpModelInfo::Init, then type = -1, wheel model = -1,
    /// bike steer angle = 999.99 (0x4479FF5C).
    #[hook(addr = 0x4C7630, conv = thiscall, name = "CVehicleModelInfo::Init", expect = "56 8B F1 E8 08 D8 FF FF", this = "CVehicleModelInfo")]
    pub fn init(self) {
        clump_init(self.ptr().cast::<crate::shared::CBaseModelInfo>());
        self.vehicle_type().write(-1);
        self.wheel_model_index().write(-1);
        self.bike_steer_angle().write(f32::from_bits(0x4479_FF5C));
    }
}

/// CRT `operator delete` (0x8213AE).
mod del {
    pub use sa_core::bindings::crt_free as operator_delete;
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::ConvertAnimFileIndex` (0x4C76D0): name → anim block index, the name is freed
    /// with `operator delete` after the lookup.
    #[hook(addr = 0x4C76D0, conv = thiscall, name = "CVehicleModelInfo::ConvertAnimFileIndex", expect = "56 8B F1 8B 86 04 03 00 00", this = "CVehicleModelInfo")]
    pub fn convert_anim_file_index(self) {
        if rd32(self.ptr(), vmi::ANIM_BLOCK) as i32 == -1 {
            return;
        }
        let idx = get_animation_block_index(self.anim_block().read());
        del::operator_delete(self.anim_block().read());
        wr32(self.ptr(), vmi::ANIM_BLOCK, idx as u32);
    }
}

/// "_vlo" / alpha-material / "windscreen" choice shared by the car and real-heli renderer CBs.
fn car_render_cb(atomic: RpAtomic, name: GPtr<u8>) -> u32 {
    if !strstr(name, STR_VLO.ptr().cast()).is_null() {
        return lit::RENDER_VEHICLE_REALLY_LOW_DETAIL_CB;
    }
    let mut alpha = 0u8;
    rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::HAS_ALPHA_MATERIAL_CB, GPtr::from_raw(&raw mut alpha));
    if alpha != 0 || strncmp(name, STR_WINDSCREEN.ptr().cast(), 10) == 0 {
        lit::RENDER_VEHICLE_HI_DETAIL_ALPHA_CB
    } else {
        lit::RENDER_VEHICLE_HI_DETAIL_CB
    }
}

/// `CVehicleModelInfo::SetAtomicRendererCB` (0x4C77E0).
#[hook(addr = 0x4C77E0, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB", expect = "56 8B 74 24 08")]
pub fn set_atomic_renderer_cb(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let name = get_frame_node_name(atomic.frame().read().into());
    let cb = car_render_cb(atomic, name);
    set_atomic_render_callback(atomic.ptr(), cb);
    hide_damaged_atomic_call(atomic);
    atomic
}

orig! {
    /// CVehicleModelInfo::HideDamagedAtomicCB (0x4C7720), called with data 0
    fn hide_damaged_atomic_cb_call(atomic: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> = cdecl 0x4C7720 => hide_damaged_atomic_cb;
}
fn hide_damaged_atomic_call(atomic: RpAtomic) {
    hide_damaged_atomic_cb_call(atomic.ptr(), GPtr::NULL);
}

/// `CVehicleModelInfo::SetAtomicRendererCB_RealHeli` (0x4C7870): "moving_rotor" / "moving_rotor2"
/// (exact, `repe cmpsb` over 13/14 bytes), else as SetAtomicRendererCB.
#[hook(addr = 0x4C7870, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB_RealHeli", expect = "53 8B 5C 24 08")]
pub fn set_atomic_renderer_cb_real_heli(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let name = get_frame_node_name(atomic.frame().read().into());
    let cb = if cmpsb_eq(name, b"moving_rotor\0") {
        lit::RENDER_HELI_ROTOR_ALPHA_CB
    } else if cmpsb_eq(name, b"moving_rotor2\0") {
        lit::RENDER_HELI_TAIL_ROTOR_ALPHA_CB
    } else {
        car_render_cb(atomic, name)
    };
    set_atomic_render_callback(atomic.ptr(), cb);
    hide_damaged_atomic_call(atomic);
    atomic
}

/// The plane/train choice: "_vlo" → `vlo`, else alpha material → `alpha`, else `hi`.
fn big_render_cb(atomic: RpAtomic, vlo: u32, hi: u32, alpha_cb: u32) -> u32 {
    let name = get_frame_node_name(atomic.frame().read().into());
    if !strstr(name, STR_VLO.ptr().cast()).is_null() {
        return vlo;
    }
    let mut alpha = 0u8;
    rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::HAS_ALPHA_MATERIAL_CB, GPtr::from_raw(&raw mut alpha));
    if alpha != 0 { alpha_cb } else { hi }
}

/// `CVehicleModelInfo::SetAtomicRendererCB_Plane` (0x4C7930).
#[hook(addr = 0x4C7930, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB_Plane", expect = "56 8B 74 24 08")]
pub fn set_atomic_renderer_cb_plane(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let cb = big_render_cb(
        atomic,
        lit::RENDER_VEHICLE_REALLY_LOW_DETAIL_CB_BIG_VEHICLE,
        lit::RENDER_VEHICLE_HI_DETAIL_CB_BIG_VEHICLE,
        lit::RENDER_VEHICLE_HI_DETAIL_ALPHA_CB_BIG_VEHICLE,
    );
    set_atomic_render_callback(atomic.ptr(), cb);
    hide_damaged_atomic_call(atomic);
    atomic
}

/// `CVehicleModelInfo::SetAtomicRendererCB_Boat` (0x4C79A0): the alpha test runs first; "boat_hi"
/// (exact, 8 bytes) → hi; else "_vlo" → lo; else alpha → alpha; else hi.
#[hook(addr = 0x4C79A0, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB_Boat", expect = "53 8B 5C 24 08")]
pub fn set_atomic_renderer_cb_boat(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let name = get_frame_node_name(atomic.frame().read().into());
    let mut alpha = 0u8;
    rp_geometry_for_all_materials(atomic.geometry().read().into(), lit::HAS_ALPHA_MATERIAL_CB, GPtr::from_raw(&raw mut alpha));
    let cb = if cmpsb_eq(name, b"boat_hi\0") {
        lit::RENDER_VEHICLE_HI_DETAIL_CB_BOAT
    } else if !strstr(name, STR_VLO.ptr().cast()).is_null() {
        lit::RENDER_VEHICLE_LO_DETAIL_CB_BOAT
    } else if alpha != 0 {
        lit::RENDER_VEHICLE_HI_DETAIL_ALPHA_CB_BOAT
    } else {
        lit::RENDER_VEHICLE_HI_DETAIL_CB_BOAT
    };
    set_atomic_render_callback(atomic.ptr(), cb);
    hide_damaged_atomic_call(atomic);
    atomic
}

/// `CVehicleModelInfo::SetAtomicRendererCB_Train` (0x4C7AA0).
#[hook(addr = 0x4C7AA0, conv = cdecl, name = "CVehicleModelInfo::SetAtomicRendererCB_Train", expect = "56 8B 74 24 08")]
pub fn set_atomic_renderer_cb_train(atomic: RpAtomic, _data: GPtr<u8>) -> RpAtomic {
    let cb = big_render_cb(
        atomic,
        lit::RENDER_VEHICLE_REALLY_LOW_DETAIL_CB_BIG_VEHICLE,
        lit::RENDER_TRAIN_HI_DETAIL_CB,
        lit::RENDER_TRAIN_HI_DETAIL_ALPHA_CB,
    );
    set_atomic_render_callback(atomic.ptr(), cb);
    hide_damaged_atomic_call(atomic);
    atomic
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetWheelPosn(int32 wheel, CVector& out, bool local)` (0x4C7D20, `ret 0xC`).
    /// Planes (type 4) with `local == false`: the frame matrix transformed by every parent
    /// (RwMatrixTransform, combine 2 = postconcat); else the frame's modelling position.
    #[hook(addr = 0x4C7D20, conv = thiscall, name = "CVehicleModelInfo::GetWheelPosn", expect = "8B 44 24 04 55", this = "CVehicleModelInfo")]
    pub fn get_wheel_posn(self, wheel: i32, out: GPtr<u8>, local: u8) {
        let id = WHEEL_FRAME_IDS.ptr().cast::<i32>().wrapping_index(wheel).read();
        let frame = RwFrame::from(get_frame_from_id(self.rw_object().read(), id));
        if self.vehicle_type().read() == 4 && local == 0 {
            let m = rw_matrix_create();
            for k in 0..16isize {
                Field::<u32>::at(m.byte_add(4 * k)).write(Field::<u32>::at(frame.modelling().ptr().byte_add(4 * k)).read());
            }
            let mut p = frame.parent().read();
            while let Some(parent) = p {
                rw_matrix_transform(m, parent.modelling().ptr(), 2);
                p = parent.parent().read();
            }
            copy3(out, RwMatrix::from(m).pos().ptr());
            rw_matrix_destroy(m);
            return;
        }
        copy3(out, frame.modelling().pos().ptr());
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::GetOriginalCompPosition(CVector& out, int32 component)` (0x4C7DD0, `ret 8`).
    #[hook(addr = 0x4C7DD0, conv = thiscall, name = "CVehicleModelInfo::GetOriginalCompPosition", expect = "8B 44 24 08 8B 49 1C", this = "CVehicleModelInfo")]
    pub fn get_original_comp_position(self, out: GPtr<u8>, component: i32) -> bool {
        let Some(frame) = Option::<RwFrame>::from(get_frame_from_id(self.rw_object().read(), component)) else {
            return false;
        };
        copy3(out, frame.modelling().pos().ptr());
        true
    }
}

/// `_ftol((rand() & 0xFFFF) * (1/32768.f) * 3.0f)` as ChooseComponent computes it inline (x87 PC=24).
pub fn rand_0_to_3(r: i32) -> i32 {
    let v = X87::from_i32(r & 0xFFFF).fmul_m(f32::from_bits(0x3800_0000)).fmul_m(3.0);
    ftol(v)
}

orig! {
    fn get_list_of_components_call(comps: u32, num: i32, out: GPtr<i32>) -> i32 = cdecl 0x4C7E50 => get_list_of_components_not_used_by_rules;
    fn choose_component_global_call(rule: i32, comps: i32) -> i32 = cdecl 0x4C7FB0 => choose_component_global;
    fn is_valid_comp_rule_call(rule: i32) -> bool = cdecl 0x4C7E10 => is_valid_comp_rule;
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::ChooseComponent` (0x4C8040). gr-deviations `VehicleModelInfo.cpp:344/348`
    /// (keep-original): the inline `_ftol(rand16 / 32768 * 3) < 2`, then `GetRandomNumberInRange`.
    #[hook(addr = 0x4C8040, conv = thiscall, name = "CVehicleModelInfo::ChooseComponent", expect = "A0 58 64 8A 00", this = "CVehicleModelInfo")]
    pub fn choose_component(self) -> i32 {
        let c = COMPS_TO_USE.ptr().cast::<i8>();
        if c.read() != -2 {
            let v = c.read() as i32;
            c.write(-2);
            return v;
        }
        let comps = rd32(self.ptr(), vmi::EXTRA_COMPS);
        let rule = comps >> 12 & 0xF;
        if rule != 0 && rule_ok(rule, OLD_WEATHER_TYPE.get(), NEW_WEATHER_TYPE.get()) {
            return choose_component_global_call(rule as i32, (comps & 0xFFF) as i32);
        }
        let r = sa_core::orig::at_site(0x4C80BC, sa_core::crt::rand);
        if rand_0_to_3(r) < 2 {
            let st = self.vehicle_struct().get();
            let mut list = [0i32; 6];
            let n = get_list_of_components_call(comps_reload(self.ptr()), st.num_extras().read() as i8 as i32, GPtr::from_raw(list.as_mut_ptr()));
            if n != 0 {
                let k = get_random_number_in_range(0, n);
                return list[k as usize];
            }
        }
        -1
    }
}

fn comps_reload(mi: GPtr<u8>) -> u32 {
    rd32(mi, vmi::EXTRA_COMPS)
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::ChooseSecondComponent` (0x4C8120). gr-deviations `VehicleModelInfo.cpp:363/367`.
    #[hook(addr = 0x4C8120, conv = thiscall, name = "CVehicleModelInfo::ChooseSecondComponent", expect = "A0 59 64 8A 00", this = "CVehicleModelInfo")]
    pub fn choose_second_component(self) -> i32 {
        let c = COMPS_TO_USE.ptr().cast::<i8>().wrapping_index(1);
        if c.read() != -2 {
            let v = c.read() as i32;
            c.write(-2);
            return v;
        }
        let comps = rd32(self.ptr(), vmi::EXTRA_COMPS);
        let rule_b = comps >> 28;
        if rule_b != 0 && rule_ok(rule_b, OLD_WEATHER_TYPE.get(), NEW_WEATHER_TYPE.get()) {
            return choose_component_global_call(rule_b as i32, (comps >> 16 & 0xFFF) as i32);
        }
        let rule_a = comps >> 12 & 0xF;
        if rule_a != 0 && is_valid_comp_rule_call(rule_a as i32) && get_random_number_in_range(0, 3) < 2 {
            let st = self.vehicle_struct().get();
            let mut list = [0i32; 6];
            let n = get_list_of_components_call(rd32(self.ptr(), vmi::EXTRA_COMPS), st.num_extras().read() as i8 as i32, GPtr::from_raw(list.as_mut_ptr()));
            if n != 0 {
                let k = get_random_number_in_range(0, n);
                return list[k as usize];
            }
        }
        -1
    }
}

/// `CVehicleModelInfo::LoadEnvironmentMaps` (0x4C8780): "white" texture from the "particle" TXD
/// (filter byte +0x50 = 2, +0x10 name byte = '@'); tail-jumps into PopCurrentTxd.
#[hook(addr = 0x4C8780, conv = cdecl, name = "CVehicleModelInfo::LoadEnvironmentMaps", expect = "56 68 48 C6 85 00")]
pub fn load_environment_maps() {
    let slot = find_txd_slot(STR_PARTICLE.ptr().cast());
    push_current_txd();
    set_current_txd(slot);
    if WHITE_TEXTURE.get().is_null() {
        WHITE_TEXTURE.set(rw_texture_read(STR_WHITE.ptr().cast(), GPtr::NULL));
        RwTexture::from(WHITE_TEXTURE.get()).name().ptr().write(b'@');
        RwTexture::from(WHITE_TEXTURE.get()).filter_addressing().ptr().write(2);
    }
    pop_current_txd();
}

/// `CVehicleModelInfo::StoreAtomicUsedMaterialsCB` (0x4C8B60): appends every mesh material of
/// atomics without id bit 0x2000 (the mesh header is re-read per mesh).
#[hook(addr = 0x4C8B60, conv = cdecl, name = "CVehicleModelInfo::StoreAtomicUsedMaterialsCB", expect = "55 56 8B 74 24 0C")]
pub fn store_atomic_used_materials_cb(atomic: RpAtomic, list: GPtr<u8>) -> RpAtomic {
    let geo = atomic.geometry().get();
    let meshes = RpMesh::from(GPtr::<u8>::from(geo.mesh().read()).byte_add(RpMeshHeader::SIZE as isize));
    if get_atomic_id(atomic.ptr()) & 0x2000 != 0 {
        return atomic;
    }
    let mut k = 0isize;
    while (k as i32) < geo.mesh().get().num_meshes().read() as i32 {
        let mat = meshes.offset(k).material().read();
        rp_material_list_append_material(list, mat.into());
        k += 1;
    }
    atomic
}

/// `CVehicleModelInfo::CollapseFramesCB` (0x4C8E30): recurse, move the objects to `data`, destroy.
#[hook(addr = 0x4C8E30, conv = cdecl, name = "CVehicleModelInfo::CollapseFramesCB", expect = "56 8B 74 24 08")]
pub fn collapse_frames_cb(frame: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> {
    rw_frame_for_all_children(frame, lit::COLLAPSE_FRAMES_CB, data.addr() as u32);
    rw_frame_for_all_objects(frame, lit::MOVE_OBJECTS_CB, data.addr() as u32);
    rw_frame_destroy(frame);
    frame
}

/// `CVehicleModelInfo::AssignRemapTxd(name, txdSlot)` (0x4C9360): "<model><digits>" → the vehicle
/// model (ids 400..630) gets the remap. The name prefix is copied with `strncpy` into a 24-byte
/// stack buffer (no bound); a name of only digits copies an empty prefix.
#[hook(addr = 0x4C9360, conv = cdecl, name = "CVehicleModelInfo::AssignRemapTxd", expect = "83 EC 18 56 57")]
pub fn assign_remap_txd(name: GPtr<u8>, slot: i16) {
    let mut len = 0isize;
    while rd8(name, len) != 0 {
        len += 1;
    }
    if isdigit(rd8(name, len - 1) as i32) == 0 {
        return;
    }
    let mut i = len - 2;
    if isdigit(rd8(name, i) as i32) != 0 {
        loop {
            i -= 1;
            if isdigit(rd8(name, i) as i32) == 0 {
                break;
            }
        }
    }
    i += 1;
    let mut buf = [0u8; 64];
    let b = GPtr::from_raw(buf.as_mut_ptr());
    strncpy(b, name, i as u32);
    wr8(b, i, 0);
    let mi = get_model_info_min_max(b, 400, 0x276);
    if !mi.is_null() && model_type_of(mi) == 6 {
        VehicleModelInfo::from(mi).add_remap(slot);
    }
}

orig! {
    /// `CBaseModelInfo::GetModelType` (vtable slot +0x10)
    fn model_type_vcall(mi: GPtr<u8>) -> u8 = thiscall vslot 0x10 => unported;
}
fn model_type_of(mi: GPtr<u8>) -> u8 {
    model_type_vcall(mi)
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetCarCustomPlate` (0x4C9450): plate material/text cleared, type 0xFF, then a
    /// generated plate ("DEFAULT" seed) set up on the clump.
    #[hook(addr = 0x4C9450, conv = thiscall, name = "CVehicleModelInfo::SetCarCustomPlate", expect = "83 EC 10 56 8B F1", this = "CVehicleModelInfo")]
    pub fn set_car_custom_plate(self) {
        wr32(self.ptr(), vmi::PLATE_MATERIAL, 0);
        wr8(self.ptr(), vmi::PLATE_TEXT, 0);
        self.plate_type().write(0xFF);
        let mut buf = [0u8; 9];
        let d = STR_DEFAULT.ptr().cast();
        for (k, b) in buf.iter_mut().enumerate().take(8) {
            *b = rd8(d, k as isize);
        }
        buf[8] = 0;
        let p = GPtr::from_raw(buf.as_mut_ptr());
        generate_plate_text(p, 8);
        let m = plate_setup_clump(self.rw_object().read(), p, self.plate_type().read());
        if !m.is_null() {
            self.plate_material().write((m).into());
        }
    }
}

/// `CVehicleModelInfo::ShutdownLightTexture` (0x4C7470).
#[hook(addr = 0x4C7470, conv = cdecl, name = "CVehicleModelInfo::ShutdownLightTexture", expect = "A1 8C E6 B4 00")]
pub fn shutdown_light_texture() {
    if !LIGHTS_TEXTURE.get().is_null() {
        rw_texture_destroy(LIGHTS_TEXTURE.get());
        LIGHTS_TEXTURE.set(GPtr::NULL);
    }
    if !LIGHTS_ON_TEXTURE.get().is_null() {
        rw_texture_destroy(LIGHTS_ON_TEXTURE.get());
        LIGHTS_ON_TEXTURE.set(GPtr::NULL);
    }
}

/// `CVehicleModelInfo::MoveObjectsCB` (0x4C7700).
#[hook(addr = 0x4C7700, conv = cdecl, name = "CVehicleModelInfo::MoveObjectsCB", expect = "8B 44 24 08 56")]
pub fn move_objects_cb(object: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> {
    rp_atomic_set_frame(object, data);
    object
}

/// `CVehicleModelInfo::ShutdownEnvironmentMaps` (0x4C87D0): byte 0xB4E6BC = 0 first, then the white
/// texture is destroyed without a null test, then the env-map frame.
#[hook(addr = 0x4C87D0, conv = cdecl, name = "CVehicleModelInfo::ShutdownEnvironmentMaps", expect = "A1 EC E3 B4 00")]
pub fn shutdown_environment_maps() {
    ENV_MAP_UNK_B4E6BC.set(0);
    rw_texture_destroy(WHITE_TEXTURE.get());
    WHITE_TEXTURE.set(GPtr::NULL);
    let f = CAR_FRAME.get();
    if !f.is_null() {
        rw_frame_destroy(f);
    }
    CAR_FRAME.set(GPtr::NULL);
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetRenderPipelines` (0x4C8900): car pipe setup, and once the env-map frame
    /// rotated 60 degrees around X.
    #[hook(addr = 0x4C8900, conv = thiscall, name = "CVehicleModelInfo::SetRenderPipelines", expect = "8B 41 1C 83 EC 0C", this = "CVehicleModelInfo")]
    pub fn set_render_pipelines(self) {
        custom_car_pipe_clump_setup(self.rw_object().read());
        if CAR_FRAME.get().is_null() {
            let mut axis = [1.0f32, 0.0, 0.0];
            let f = rw_frame_create();
            CAR_FRAME.set(f);
            rw_matrix_rotate(f.byte_add(0x10), GPtr::from_raw(axis.as_mut_ptr()).cast(), 60.0, 0);
            rw_frame_update_objects(CAR_FRAME.get());
            rw_frame_get_ltm(CAR_FRAME.get());
        }
    }
}

/// `CVehicleModelInfo::SetDirtTextures(CVehicleModelInfo*, int32 level)` (0x5D5DB0): the first 16
/// dirt materials get `CCarFXRenderer::ms_aDirtTextures[level]` (0xC02BD0).
#[hook(addr = 0x5D5DB0, conv = cdecl, name = "CVehicleModelInfo::SetDirtTextures", expect = "53 8B 5C 24 0C")]
pub fn set_dirt_textures(mi: GPtr<u8>, level: i32) {
    for k in 0..16isize {
        let m = rdp(mi, vmi::DIRT_MATERIALS + 4 * k);
        if !m.is_null() {
            let t = GPtr::<GPtr<u8>>::from_addr(0xC02BD0).wrapping_index(level).read();
            rp_material_set_texture(m, t);
        }
    }
}

/// `CVehicleModelInfo::SetEnvironmentMapCB` (0x4C8840): data 0xFFFF → effects off; env-map
/// materials get the car frame, the white texture when untextured, coefficient 0.25.
#[hook(addr = 0x4C8840, conv = cdecl, name = "CVehicleModelInfo::SetEnvironmentMapCB", expect = "81 7C 24 08 FF FF 00 00")]
pub fn set_environment_map_cb(mat: GPtr<u8>, data: u32) -> GPtr<u8> {
    let material = RpMaterial::from(mat);
    if data == 0xFFFF {
        rp_mat_fx_material_set_effects(mat, 0);
        return mat;
    }
    if rp_mat_fx_material_get_effects(mat) as i32 == 2 {
        rp_mat_fx_material_set_env_map_frame(mat, CAR_FRAME.get());
        if material.texture().read().is_none() {
            rp_material_set_texture(mat, WHITE_TEXTURE.get());
        }
        rp_mat_fx_material_set_env_map_coefficient(mat, ENV_MAP_COEFF.get());
    }
    mat
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::ReduceMaterialsInVehicle` (0x4C8BD0): collects the used materials of the
    /// clump and the extras into a scratch-pad material list {Malloc(0x50), 0, 0x14}, timed with
    /// GetCurrentTimeInCycles (results unused), then clears atomic flag 0x2000 on the clump.
    #[hook(addr = 0x4C8BD0, conv = thiscall, name = "CVehicleModelInfo::ReduceMaterialsInVehicle", expect = "83 EC 0C 55 56", this = "CVehicleModelInfo")]
    pub fn reduce_materials_in_vehicle(self) {
        let clump = self.rw_object().read();
        lock_scratch_pad();
        init_scratch_pad();
        // RpMaterialList { materials, numMaterials, space }
        let mut list = MaterialList { materials: GPtr::NULL, count: 0, space: 0x14 };
        list.materials = malloc(0x50, 0);
        let lp = GPtr::from_raw(&raw mut list).cast::<u8>();
        get_current_time_in_cycles();
        rp_clump_for_all_atomics(clump, lit::STORE_ATOMIC_USED_MATERIALS_CB, lp.addr() as u32);
        let mut k = 0;
        loop {
            let st = self.vehicle_struct().get();
            if k >= st.num_extras().read() as i8 as i32 {
                break;
            }
            store_atomic_used_materials_call(rdp(st.ptr(), vs::EXTRAS + 4 * k as isize), lp);
            k += 1;
        }
        get_current_time_in_cycles();
        get_cycles_per_millisecond();
        rp_material_list_deinitialize(lp);
        release_scratch_pad();
        clear_clump_for_all_atomics_flag(clump, 0x2000);
    }
}

use sa_core::bindings::rw_frame_transform;
orig! {
    fn store_atomic_used_materials_call(atomic: GPtr<u8>, list: GPtr<u8>) -> GPtr<u8> = cdecl 0x4C8B60 => store_atomic_used_materials_cb;
    /// CPool<CVehicleStructure>::New (0x4C94C0)
    fn vehicle_structure_pool_new(pool: GPtr<u8>) -> GPtr<u8> = thiscall 0x4C94C0 => unported;
    /// CVehicleStructure::~CVehicleStructure (0x4C7410)
    fn vehicle_structure_dtor(st: GPtr<u8>) = thiscall 0x4C7410 => unported;
    /// RwHelper GetFirstChild (0x734900)
    fn get_first_child(frame: GPtr<u8>) -> GPtr<u8> = cdecl 0x734900 => unported;
}

/// `CVehicleStructure::m_pInfoPool` (0xB4E680), foreign (owner: misc, CPool<CVehicleStructure>).
fn vehicle_structure_pool() -> GPtr<u8> {
    GPtr::<GPtr<u8>>::from_addr(0xB4E680).read()
}

/// `RwObjectNameIdAssocation` entry of a vehicle description (12 bytes: name, hier id, flags).
fn desc_name_at(table: GPtr<u8>, k: isize) -> GPtr<u8> {
    RwObjectNameIdAssocation::from(table).offset(k).name().read()
}

fn desc(table: GPtr<u8>, k: isize) -> (GPtr<u8>, i32, u32) {
    let d = RwObjectNameIdAssocation::from(table).offset(k);
    (d.name().read(), d.hierarchy_id().read() as i32, d.flags().read())
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::PreprocessHierarchy` (0x4C8E60). Two passes over
    /// `ms_vehicleDescs[type]` (ported from the bytes; see the module notes):
    /// 1. entries with flags 0x20208: dummies (8: position through the ancestors, frame destroyed),
    ///    upgrades (0x20000: position, rotation and parent hierarchy id), extras (atomic detached and
    ///    stored); entries with 0x110000: the first atomic below the frame (0x10000 → wheel, else the
    ///    "other" wheel atomic);
    /// 2. other entries: door count (0x10), ok/damaged pairs (2), component flags, wheel clones.
    #[hook(addr = 0x4C8E60, conv = thiscall, name = "CVehicleModelInfo::PreprocessHierarchy", expect = "55 8B EC 83 E4 F8", this = "CVehicleModelInfo")]
    pub fn preprocess_hierarchy(self) {
        let hbase = 0xC2B9DC + (self.handling_id().read() as u8) as usize * 0xE0;
        let table_slot = VEHICLE_DESCS.ptr().cast::<u32>().wrapping_index((self.vehicle_type().read() as u32) as i32);
        let table = || GPtr::<u8>::from_addr(table_slot.read() as usize);
        self.num_doors().write(0);
        let mut wheel: GPtr<u8> = GPtr::NULL;
        let mut other: GPtr<u8> = GPtr::NULL;
        let clump_frame = || RpClump::from(self.rw_object().read()).frame().read().into();
        if !desc_name_at(table(), 0).is_null() {
            let mut k = 0isize;
            loop {
                let (name, _, flags) = desc(table(), k);
                if flags & 0x20208 != 0 {
                    let mut search: [GPtr<u8>; 2] = [name, GPtr::NULL];
                    rw_frame_for_all_children(clump_frame(), lit::FIND_FRAME_FROM_NAME_WITHOUT_ID_CB, GPtr::<u8>::addr(GPtr::from_raw(search.as_mut_ptr()).cast()) as u32);
                    if let Some(frame) = Option::<RwFrame>::from(search[1]) {
                        let (_, id, flags) = desc(table(), k);
                        if flags & 8 != 0 {
                            let pos = frame.modelling().pos();
                            let (x, y, z) = (pos.x().bits().read(), pos.y().bits().read(), pos.z().bits().read());
                            let d = self.vehicle_struct().get().av_dummy_pos().at(id as usize);
                            d.x().bits().write(x);
                            d.y().bits().write(y);
                            d.z().bits().write(z);
                            let mut p = frame.parent().read();
                            while let Some(parent) = p
                                && parent.parent().read().is_some()
                            {
                                let id = desc(table(), k).1;
                                let d = self.vehicle_struct().get().av_dummy_pos().at(id as usize).ptr();
                                rw_v3d_transform_points(d.cast::<f32>(), d.cast::<f32>(), 1, parent.modelling().ptr());
                                p = parent.parent().read();
                            }
                            rw_frame_destroy(frame.ptr());
                        } else if flags & 0x20000 != 0 {
                            let hier = get_frame_hierarchy_id(frame.parent().read().into());
                            let pos = frame.modelling().pos();
                            let (x, y, z) = (pos.x().bits().read(), pos.y().bits().read(), pos.z().bits().read());
                            let up = self.vehicle_struct().get().upgrades().at(id as usize).position();
                            up.x().bits().write(x);
                            up.y().bits().write(y);
                            up.z().bits().write(z);
                            quaternion_set(self.vehicle_struct().get().upgrades().at(id as usize).rotation().ptr(), frame.modelling().ptr());
                            self.vehicle_struct().get().upgrades().at(id as usize).parent_component_id().write(hier);
                        } else {
                            let frame = frame.ptr();
                            let atomic = get_first_object(frame);
                            rp_clump_remove_atomic(self.rw_object().read(), atomic);
                            rw_frame_remove_child(frame);
                            self.set_vehicle_component_flags(frame, desc(table(), k).2);
                            let st = self.vehicle_struct().get();
                            let n = st.num_extras().read() as i8 as usize;
                            st.extras().at(n).write(atomic.into());
                            let st = self.vehicle_struct().get();
                            st.num_extras().write(st.num_extras().read().wrapping_add(1));
                        }
                    }
                }
                let (_, id, flags) = desc(table(), k);
                if flags & 0x11_0000 != 0 {
                    let mut search: [GPtr<u8>; 2] = [GPtr::from_addr(id as u32 as usize), GPtr::NULL];
                    rw_frame_for_all_children(clump_frame(), lit::FIND_FRAME_FROM_ID_CB, GPtr::<u8>::addr(GPtr::from_raw(search.as_mut_ptr()).cast()) as u32);
                    let mut f = search[1];
                    while !f.is_null() {
                        if !get_first_object(f).is_null() {
                            if desc(table(), k).2 & 0x1_0000 != 0 {
                                wheel = get_first_object(f);
                            } else {
                                other = get_first_object(f);
                            }
                            break;
                        }
                        f = get_first_child(f);
                    }
                }
                k += 1;
                if desc_name_at(table(), k).is_null() {
                    break;
                }
            }
        }
        if desc_name_at(table(), 0).is_null() {
            return;
        }
        let mut k = 0isize;
        loop {
            let (_, id, flags) = desc(table(), k);
            if flags & 0x20208 == 0 {
                let mut search: [GPtr<u8>; 2] = [GPtr::from_addr(id as u32 as usize), GPtr::NULL];
                rw_frame_for_all_children(clump_frame(), lit::FIND_FRAME_FROM_ID_CB, GPtr::<u8>::addr(GPtr::from_raw(search.as_mut_ptr()).cast()) as u32);
                let frame = search[1];
                if !frame.is_null() {
                    if desc(table(), k).2 & 0x10 != 0 {
                        self.num_doors().write(self.num_doors().read().wrapping_add(1));
                    }
                    if desc(table(), k).2 & 2 != 0 {
                        let mut pair: [GPtr<u8>; 2] = [GPtr::NULL, GPtr::NULL];
                        rw_frame_for_all_children(frame, lit::COLLAPSE_FRAMES_CB, frame.addr() as u32);
                        rw_frame_update_objects(frame);
                        rw_frame_for_all_objects(frame, lit::GET_OK_AND_DAMAGED_ATOMIC_CB, GPtr::<u8>::addr(GPtr::from_raw(pair.as_mut_ptr()).cast()) as u32);
                        let (ok, dam) = (pair[0], pair[1]);
                        if !ok.is_null() && !dam.is_null() {
                            let (ok, dam) = (RpAtomic::from(ok), RpAtomic::from(dam));
                            dam.render_callback().write(ok.render_callback().read());
                            if dam.render_callback().read() == 0 {
                                dam.render_callback().write(lit::ATOMIC_DEFAULT_RENDER_CB);
                            }
                            let hid = desc(table(), k).1 as u32;
                            let st = self.vehicle_struct().get();
                            st.mask_components_damagable().write(st.mask_components_damagable().read() | 1u32.wrapping_shl(hid & 31));
                        }
                    }
                    self.set_vehicle_component_flags(frame, desc(table(), k).2);
                    let flags = desc(table(), k).2;
                    if flags & 0x1_0004 == 0 {
                        if flags & 0x20_0000 != 0 && !other.is_null() {
                            let c = rp_atomic_clone(other);
                            rp_atomic_set_frame(c, frame);
                            rp_clump_add_atomic(self.rw_object().read(), c);
                            set_atomic_render_callback(c, lit::RENDER_WHEEL_ATOMIC_CB);
                        }
                    } else if !wheel.is_null() {
                        if flags & 0x1_0000 == 0 {
                            let c = rp_atomic_clone(wheel);
                            rp_atomic_set_frame(c, frame);
                            rp_clump_add_atomic(self.rw_object().read(), c);
                            set_atomic_render_callback(c, lit::RENDER_WHEEL_ATOMIC_CB);
                            let id = desc(table(), k).1;
                            let hflags = GPtr::<u32>::from_addr(hbase + 0xCC).read();
                            if id != 2 && id != 5 && hflags & 0x2000_0000 != 0 {
                                let c = rp_atomic_clone(wheel);
                                let f = rw_frame_create();
                                rp_atomic_set_frame(c, f);
                                rw_frame_add_child(frame, f);
                                let x = (WHEEL_SCALE.get() * f32::from_bits(0xBE80_0000)).to_bits();
                                let m = RwFrame::from(f).modelling();
                                let fl = m.flags().read();
                                m.forward().z().write(1.0);
                                m.up().y().write(1.0);
                                m.pos().x().bits().write(x);
                                m.right().x().write(1.0);
                                m.up().x().write(0.0);
                                m.right().z().write(0.0);
                                m.right().y().write(0.0);
                                m.forward().y().write(0.0);
                                m.forward().x().write(0.0);
                                m.up().z().write(0.0);
                                m.pos().z().write(0.0);
                                m.pos().y().write(0.0);
                                m.flags().write(fl | 0x2_0003);
                                rp_clump_add_atomic(self.rw_object().read(), c);
                                set_atomic_render_callback(c, lit::RENDER_WHEEL_ATOMIC_CB);
                            }
                        } else {
                            rw_frame_for_all_children(frame, lit::COLLAPSE_FRAMES_CB, frame.addr() as u32);
                            rw_frame_update_objects(frame);
                            set_atomic_render_callback(wheel, lit::RENDER_WHEEL_ATOMIC_CB);
                        }
                    }
                }
            }
            k += 1;
            if desc_name_at(table(), k).is_null() {
                break;
            }
        }
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::SetClump(RpClump*)` (0x4C95C0, `ret 4`). gr-deviations
    /// `VehicleModelInfo.cpp:242` (keep-original): no dirt-material pass.
    #[hook(addr = 0x4C95C0, conv = thiscall, name = "CVehicleModelInfo::SetClump", expect = "6A FF 68 6B BC 83 00", this = "CVehicleModelInfo")]
    pub fn set_clump(self, clump: GPtr<u8>) {
        let p = vehicle_structure_pool_new(vehicle_structure_pool());
        let st = if p.is_null() { None } else { Some(vehicle_structure_ctor(p.into())) };
        self.vehicle_struct().write(st);
        clump_set_clump(self.ptr().cast::<crate::shared::CBaseModelInfo>(), clump);
        self.set_atomic_render_callbacks();
        let ids = VEHICLE_DESCS.ptr().cast::<u32>().wrapping_index((self.vehicle_type().read() as u32) as i32).read();
        clump_set_frame_ids(self.ptr().cast::<crate::shared::CBaseModelInfo>(), GPtr::<u8>::from_addr(ids as usize));
        self.set_render_pipelines();
        self.preprocess_hierarchy();
        self.reduce_materials_in_vehicle();
        for colour in [self.current_primary_color(), self.current_secondary_color(), self.current_tertiary_color(), self.current_quaternary_color()] {
            colour.write(0xFF);
        }
        self.set_car_custom_plate();
    }
}

/// Clones extra `comp` onto the clump under `parent` (CreateInstance).
fn attach_extra(mi: VehicleModelInfo, clump: GPtr<u8>, parent: GPtr<u8>, comp: i32) {
    let Some(extra) = mi.vehicle_struct().get().extras().at(comp as usize).read() else {
        return;
    };
    let c = rp_atomic_clone(extra.ptr());
    let f = rw_frame_create();
    let ex = mi.vehicle_struct().get().extras().at(comp as usize).get();
    rw_frame_transform(f, ex.frame().get().modelling().ptr(), 0);
    rp_atomic_set_frame(c, f);
    rp_clump_add_atomic(clump, c);
    rw_frame_add_child(parent, f);
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::CreateInstance` (0x4C9680): the clump plus up to two chosen extras
    /// (`ms_compsUsed`), then env maps off-flagged with data 0.
    #[hook(addr = 0x4C9680, conv = thiscall, name = "CVehicleModelInfo::CreateInstance", expect = "83 EC 08 56 57", this = "CVehicleModelInfo")]
    pub fn create_instance(self) -> GPtr<u8> {
        let clump = clump_create_instance(self.ptr());
        let used = COMPS_USED.ptr().cast::<u8>();
        if self.vehicle_struct().get().num_extras().read() == 0 {
            used.write(0xFF);
            used.wrapping_index(1).write(0xFF);
        } else {
            let ty = self.vehicle_type().read();
            let mut parent = GPtr::NULL;
            if ty == 9 || ty == 10 || ty < 5 {
                parent = get_frame_from_id(clump, 1);
            }
            if parent.is_null() {
                parent = RpClump::from(clump).frame().read().into();
            }
            let c1 = self.choose_component();
            if c1 != -1 {
                attach_extra(self, clump, parent, c1);
            }
            used.write(c1 as u8);
            let c2 = self.choose_second_component();
            if c2 != -1 {
                attach_extra(self, clump, parent, c2);
            }
            used.wrapping_index(1).write(c2 as u8);
        }
        rp_clump_for_all_atomics(clump, lit::SET_ENVIRONMENT_MAP_ATOMIC_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        clump
    }
}

#[hook]
impl VehicleModelInfo {
    /// `CVehicleModelInfo::DeleteRwObject` (0x4C9890): the vehicle structure is destroyed and returned
    /// to its pool (inline CPool delete: map |= 0x80, first-free lowered), then
    /// CClumpModelInfo::DeleteRwObject (tail jump).
    #[hook(addr = 0x4C9890, conv = thiscall, name = "CVehicleModelInfo::DeleteRwObject", expect = "56 57 8B F9 8B 77 5C", this = "CVehicleModelInfo")]
    pub fn delete_rw_object(self) {
        let st = self.vehicle_struct().get();
        if !st.is_null() {
            vehicle_structure_dtor(st.ptr());
            let pool = vehicle_structure_pool().cast::<sa_core::pool::CPool<sa_core::pools::Slot<0x314>>>();
            sa_core::pool::pool_delete(pool, st.ptr().cast());
            self.vehicle_struct().write(None);
        }
        clump_delete_rw_object(self.ptr().cast::<crate::shared::CBaseModelInfo>());
    }
}

use sa_core::bindings::file_close as close_file;
use crate::bindings::loading_screen_new_chunk_loaded as new_chunk_loaded;
use sa_core::bindings::open_file;
use crate::bindings::txd_add_ref;
use sa_core::bindings::add_txd_slot;
use sa_core::bindings::load_txd;
orig! {
    fn load_vehicle_colours_call() = cdecl 0x5B6890 => load_vehicle_colours;
    fn load_vehicle_upgrades_call() = cdecl 0x5B65A0 => load_vehicle_upgrades;
    fn load_environment_maps_call() = cdecl 0x4C8780 => load_environment_maps;
    /// CPool<CVehicleStructure>::CPool(size, name) (0x5B8340)
    fn vehicle_structure_pool_ctor(pool: GPtr<u8>, size: i32, name: GPtr<u8>) -> GPtr<u8> = thiscall 0x5B8340 => unported;
    /// CCarFXRenderer::InitialiseDirtTexture (0x5D5BC0)
    fn initialise_dirt_texture() = cdecl 0x5D5BC0 => unported;
    /// CAtomicModelInfo::SetupVehicleUpgradeFlags (0x4C4570)
    fn setup_vehicle_upgrade_flags(mi: GPtr<u8>, name: GPtr<u8>) = thiscall 0x4C4570 => unported;
    fn add_wheel_upgrade_call(set: i32, model: i32) = cdecl 0x4C8700 => add_wheel_upgrade_i32;
    fn add_upgrade_link_call(list: GPtr<u8>, u1: i32, u2: i32) = thiscall 0x4C74B0 => add_upgrade_link_i32;
    /// CRT `sscanf` (0x8220AD), up to 34 targets
    fn sscanf(s: GPtr<u8>, fmt: GPtr<u8>, a0: GPtr<u8>, a1: GPtr<u8>, a2: GPtr<u8>, a3: GPtr<u8>, a4: GPtr<u8>, a5: GPtr<u8>, a6: GPtr<u8>, a7: GPtr<u8>, a8: GPtr<u8>, a9: GPtr<u8>, a10: GPtr<u8>, a11: GPtr<u8>, a12: GPtr<u8>, a13: GPtr<u8>, a14: GPtr<u8>, a15: GPtr<u8>, a16: GPtr<u8>, a17: GPtr<u8>, a18: GPtr<u8>, a19: GPtr<u8>, a20: GPtr<u8>, a21: GPtr<u8>, a22: GPtr<u8>, a23: GPtr<u8>, a24: GPtr<u8>, a25: GPtr<u8>, a26: GPtr<u8>, a27: GPtr<u8>, a28: GPtr<u8>, a29: GPtr<u8>, a30: GPtr<u8>, a31: GPtr<u8>, a32: GPtr<u8>, a33: GPtr<u8>, a34: GPtr<u8>, a35: GPtr<u8>, a36: GPtr<u8>, a37: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
}

// phase B/C target of an `orig!` declaration (unused in phase A)
#[cfg_attr(sa_phase_a, allow(dead_code))]
fn add_wheel_upgrade_i32(set: i32, model: i32) {
    add_wheel_upgrade(set, model as i16)
}
// phase B/C target of an `orig!` declaration (unused in phase A)
#[cfg_attr(sa_phase_a, allow(dead_code))]
fn add_upgrade_link_i32(list: GPtr<u8>, u1: i32, u2: i32) {
    add_upgrade_link(list, u1 as i16, u2 as i16)
}

/// `sscanf` with a list of targets (the rest passed as null; `sscanf` ignores extra arguments).
/// 38 slots: the largest caller is the 2dfx type-5 line in `CFileLoader::Load2dEffect` (38 targets).
pub fn sscanf_n(line: GPtr<u8>, fmt: GPtr<u8>, t: &[GPtr<u8>]) -> i32 {
    let mut a = [GPtr::<u8>::NULL; 38];
    a[..t.len()].copy_from_slice(t);
    sscanf(
        line, fmt, a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11], a[12], a[13], a[14],
        a[15], a[16], a[17], a[18], a[19], a[20], a[21], a[22], a[23], a[24], a[25], a[26], a[27], a[28], a[29],
        a[30], a[31], a[32], a[33], a[34], a[35], a[36], a[37],
    )
}

/// `CVehicleModelInfo::SetupCommonData` (0x5B8F00): colours, upgrades, env maps (a loading-screen
/// chunk after each), the shared "vehicle" TXD and its light textures, the CVehicleStructure pool
/// (50, "VehicleStruct", or the size a host raised it to), the dirt textures.
#[hook(addr = 0x5B8F00, conv = cdecl, name = "CVehicleModelInfo::SetupCommonData", expect = "6A FF 68 5B D5 83 00")]
pub fn setup_common_data() {
    load_vehicle_colours_call();
    new_chunk_loaded();
    load_vehicle_upgrades_call();
    new_chunk_loaded();
    load_environment_maps_call();
    new_chunk_loaded();
    let mut slot = find_txd_slot(STR_VEHICLE.ptr().cast());
    if slot == -1 {
        slot = add_txd_slot(STR_VEHICLE.ptr().cast());
    }
    load_txd(slot, STR_MODELS_GENERIC_VEHICLE_TXD.ptr().cast());
    txd_add_ref(slot);
    if slot != -1 {
        VEHICLE_TXD.set(crate::shared::txd_entry(slot).rw_dictionary().read().into());
    }
    LIGHTS_TEXTURE.set(rw_tex_dictionary_find_named_texture(VEHICLE_TXD.get(), STR_VEHICLELIGHTS128.ptr().cast()));
    LIGHTS_ON_TEXTURE.set(rw_tex_dictionary_find_named_texture(VEHICLE_TXD.get(), STR_VEHICLELIGHTSON128.ptr().cast()));
    new_chunk_loaded();
    let p = operator_new(0x14);
    let pool = if p.is_null() { GPtr::NULL } else { vehicle_structure_pool_ctor(p, sa_core::options::limit(sa_core::options::Limit::VehicleStructures) as i32, STR_VEHICLESTRUCT.ptr().cast()) };
    GPtr::<GPtr<u8>>::from_addr(0xB4E680).write(pool);
    initialise_dirt_texture();
}

/// `CVehicleModelInfo::LoadVehicleUpgrades` (0x5B65A0): DATA\CARMODS.DAT, sections link / mods /
/// wheel ... end (`strncmp` prefixes), tokens split by `strtok(" \t,")`. Reproduced quirks: a
/// section header is only recognised outside a section; "end" is tested before the section's own
/// handling; model lookups are not null-checked before SetupVehicleUpgradeFlags; the link line's
/// second token is not null-checked; `ms_numWheelUpgrades` is cleared as two dwords.
#[hook(addr = 0x5B65A0, conv = cdecl, name = "CVehicleModelInfo::LoadVehicleUpgrades", expect = "83 EC 18 53 56")]
pub fn load_vehicle_upgrades() {
    let mut delim: u32 = 0x002C_0920; // " \t,"
    let dp = GPtr::from_raw(&raw mut delim).cast::<u8>();
    let mut state: i32 = 0;
    let f = open_file(STR_DATA_CARMODS_DAT.ptr().cast(), sa_core::rdata::MODE_READ.ptr().cast());
    NUM_WHEEL_UPGRADES.ptr().cast::<u32>().write(0);
    NUM_WHEEL_UPGRADES.ptr().cast::<u32>().wrapping_index(1).write(0);
    let mut id: i32 = 0;
    let mut id1: i32 = 0;
    let mut wheel_set: i32 = 0;
    let idp = GPtr::from_raw(&raw mut id);
    let id1p = GPtr::from_raw(&raw mut id1);
    let mut line = load_line(f);
    while !line.is_null() {
        let c = line.read();
        if c != b'#' && c != 0 {
            if state == 0 {
                if strncmp(STR_LINK.ptr().cast(), line, 4) == 0 {
                    state = 1;
                } else if strncmp(STR_MODS.ptr().cast(), line, 4) == 0 {
                    state = 2;
                } else if strncmp(STR_WHEEL.ptr().cast(), line, 5) == 0 {
                    state = 3;
                }
            } else {
                if strncmp(STR_END.ptr().cast(), line, 3) == 0 {
                    state = 0;
                }
                match state {
                    3 => {
                        id = -1;
                        sscanf_n(line, sa_core::rdata::FORMAT_INT.ptr().cast(), &[GPtr::from_raw(&raw mut wheel_set).cast()]);
                        strtok(line, dp);
                        let mut tok = strtok(GPtr::NULL, dp);
                        while !tok.is_null() {
                            let m = get_model_info_full(tok, idp.cast::<i32>()).cast::<u8>();
                            setup_vehicle_upgrade_flags(m, tok);
                            add_wheel_upgrade_call(wheel_set, id);
                            tok = strtok(GPtr::NULL, dp);
                        }
                    }
                    2 => {
                        let tok = strtok(line, dp);
                        if !tok.is_null() {
                            id = -1;
                            let veh = get_model_info_full(tok, idp.cast::<i32>()).cast::<u8>();
                            let mut n = 0isize;
                            let mut tok = strtok(GPtr::NULL, dp);
                            while !tok.is_null() {
                                let m = get_model_info_full(tok, idp.cast::<i32>()).cast::<u8>();
                                setup_vehicle_upgrade_flags(m, tok);
                                wr16(veh, vmi::UPGRADES + 2 * n, id as i16);
                                n += 1;
                                tok = strtok(GPtr::NULL, dp);
                            }
                            let m = get_model_info_full(STR_HYDRALICS.ptr().cast(), idp.cast::<i32>()).cast::<u8>();
                            setup_vehicle_upgrade_flags(m, STR_HYDRALICS.ptr().cast());
                            wr16(veh, vmi::UPGRADES + 2 * n, id as i16);
                            let m = get_model_info_full(STR_STEREO.ptr().cast(), idp.cast::<i32>()).cast::<u8>();
                            setup_vehicle_upgrade_flags(m, STR_STEREO.ptr().cast());
                            wr16(veh, vmi::UPGRADES + 2 + 2 * n, id as i16);
                        }
                    }
                    1 => {
                        id1 = -1;
                        id = -1;
                        let tok = strtok(line, dp);
                        if !tok.is_null() {
                            let m = get_model_info_full(tok, id1p.cast::<i32>()).cast::<u8>();
                            setup_vehicle_upgrade_flags(m, tok);
                            let tok2 = strtok(GPtr::NULL, dp);
                            let m = get_model_info_full(tok2, idp.cast::<i32>()).cast::<u8>();
                            setup_vehicle_upgrade_flags(m, tok2);
                            add_upgrade_link_call(LINKED_UPGRADES.ptr().cast(), id1, id);
                        }
                    }
                    _ => {}
                }
            }
        }
        line = load_line(f);
    }
    close_file(f);
}

/// `CVehicleModelInfo::LoadVehicleColours` (0x5B6890): DATA\CARCOLS.DAT read with CFileMgr::ReadLine
/// (0x400, the length comes from the protection chunk 0x405FB1). gr-deviations
/// `VehicleModelInfo.cpp:1328` (keep-original): ',' and '\r' → ' ', no "%d.%d %d" retry, r/g/b
/// kept from the previous "col" line. Section headers: "col", "car4" (tested before "car"), "car",
/// "end"; a "col" line also scans for a '#' (result unused). The r/g/b locals start at 0 here (the
/// original's first values are stack contents; every shipped "col" line sets all three before use
/// of a partial line).
#[hook(addr = 0x5B6890, conv = cdecl, name = "CVehicleModelInfo::LoadVehicleColours", expect = "81 EC D8 04 00 00")]
pub fn load_vehicle_colours() {
    let f = open_file(STR_DATA_CARCOLS_DAT.ptr().cast(), sa_core::rdata::MODE_READ.ptr().cast());
    let mut buf = [0u8; 0x400 + 8];
    let b = GPtr::from_raw(buf.as_mut_ptr());
    let mut state = 0;
    let mut colour: GPtr<u8> = GPtr::from_addr(0xB4E481);
    let (mut r, mut g, mut bl) = (0i32, 0i32, 0i32);
    let mut vals = [0i32; 32];
    let mut name = [0u8; 64];
    while read_line(f, b, 0x400) {
        // skip leading bytes <= 0x20 up to NUL / '\n'
        let mut i = 0isize;
        if b.read() <= 0x20 {
            loop {
                let c = rd8(b, i);
                if c == 0 || c == b'\n' {
                    break;
                }
                i += 1;
                if rd8(b, i) > 0x20 {
                    break;
                }
            }
        }
        let start = i;
        let mut j = i;
        while rd8(b, j) != b'\n' && rd8(b, j) != 0 {
            if rd8(b, j) == b',' || rd8(b, j) == b'\r' {
                wr8(b, j, b' ');
            }
            j += 1;
        }
        wr8(b, j, 0);
        let line = b.byte_add(start);
        let c0 = line.read();
        if c0 == b'#' || c0 == 0 {
            continue;
        }
        if state == 0 {
            if c0 == b'c' && line.byte_add(1).read() == b'o' && line.byte_add(2).read() == b'l' {
                state = 1;
            } else if c0 == b'c' && line.byte_add(1).read() == b'a' && line.byte_add(2).read() == b'r' && line.byte_add(3).read() == b'4' {
                state = 3;
            } else if c0 == b'c' && line.byte_add(1).read() == b'a' && line.byte_add(2).read() == b'r' {
                state = 2;
            }
            continue;
        }
        if c0 == b'e' && line.byte_add(1).read() == b'n' && line.byte_add(2).read() == b'd' {
            state = 0;
            continue;
        }
        match state {
            1 => {
                sscanf_n(
                    line,
                    FMT_D_D_D.ptr().cast(),
                    &[
                        GPtr::from_raw(&raw mut r).cast(),
                        GPtr::from_raw(&raw mut g).cast(),
                        GPtr::from_raw(&raw mut bl).cast(),
                    ],
                );
                wr8(colour, 0, g as u8);
                wr8(colour, -1, r as u8);
                wr8(colour, 1, bl as u8);
                wr8(colour, 2, 0xFF);
                if line.read() != b'#' {
                    let mut p = line;
                    loop {
                        p = p.byte_add(1);
                        if p.read() == b'#' {
                            break;
                        }
                    }
                }
                colour = colour.byte_add(4);
            }
            2 | 3 => {
                let per = if state == 2 { 2 } else { 4 };
                let mut t: [GPtr<u8>; 33] = [GPtr::NULL; 33];
                t[0] = GPtr::from_raw(name.as_mut_ptr());
                for k in 0..(if per == 2 { 16 } else { 32 }) {
                    t[1 + k] = GPtr::from_raw(&raw mut vals[k]).cast();
                }
                let fmt = if per == 2 { 0x8696E4 } else { 0x869680 };
                let n = sscanf_n(line, s(fmt), &t);
                let mi = get_model_info_full(GPtr::from_raw(name.as_mut_ptr()), GPtr::NULL).cast::<u8>();
                // (n - 1) / per, signed toward zero, stored as a byte
                let nv = ((n - 1) / per) as u8;
                wr8(mi, vmi::NUM_COLOR_VARIATIONS, nv);
                let mut v = 0usize;
                while (v as i32) < rd8(mi, vmi::NUM_COLOR_VARIATIONS) as i32 {
                    let at = |k: usize| vals.get(k).copied().unwrap_or(0) as u8;
                    if per == 2 {
                        wr8(mi, vmi::PRIMARY_COLORS + v as isize, at(2 * v));
                        wr8(mi, vmi::SECONDARY_COLORS + v as isize, at(2 * v + 1));
                        wr8(mi, vmi::TERTIARY_COLORS + v as isize, 0);
                        wr8(mi, vmi::QUATERNARY_COLORS + v as isize, 0);
                    } else {
                        wr8(mi, vmi::PRIMARY_COLORS + v as isize, at(4 * v));
                        wr8(mi, vmi::SECONDARY_COLORS + v as isize, at(4 * v + 1));
                        wr8(mi, vmi::TERTIARY_COLORS + v as isize, at(4 * v + 2));
                        wr8(mi, vmi::QUATERNARY_COLORS + v as isize, at(4 * v + 3));
                    }
                    v += 1;
                }
            }
            _ => {}
        }
    }
    close_file(f);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_VEHICLE_MODEL_INFO_DESTRUCTOR,
    HOOK_VEHICLE_MODEL_INFO_GET_NUM_DOORS,
    HOOK_ADD_UPGRADE_LINK,
    HOOK_FIND_OTHER_UPGRADE,
    HOOK_VEHICLE_MODEL_INFO_GET_ANIM_FILE_INDEX,
    HOOK_HAS_ALPHA_MATERIAL_CB,
    HOOK_IS_VALID_COMP_RULE,
    HOOK_GET_LIST_OF_COMPONENTS_NOT_USED_BY_RULES,
    HOOK_COUNT_COMPS_IN_RULE,
    HOOK_VEHICLE_MODEL_INFO_IS_UPGRADE_AVAILABLE,
    HOOK_SET_EDITABLE_MATERIALS_CB_MATERIAL,
    HOOK_REMOVE_WINDOW_ALPHA_CB,
    HOOK_RESET_EDITABLE_MATERIALS,
    HOOK_VEHICLE_MODEL_INFO_SET_VEHICLE_COLOUR,
    HOOK_VEHICLE_MODEL_INFO_GET_NUM_REMAPS,
    HOOK_VEHICLE_MODEL_INFO_ADD_REMAP,
    HOOK_ADD_WHEEL_UPGRADE,
    HOOK_GET_NUM_WHEEL_UPGRADES,
    HOOK_GET_WHEEL_UPGRADE,
    HOOK_VEHICLE_MODEL_INFO_GET_CUSTOM_CAR_PLATE_TEXT,
    HOOK_VEHICLE_MODEL_INFO_SET_CUSTOM_CAR_PLATE_TEXT,
    HOOK_GET_MAXIMUM_NUMBER_OF_PASSENGERS_FROM_NUMBER_OF_DOORS,
    HOOK_SETUP_LIGHT_FLAGS,
    HOOK_VEHICLE_STRUCTURE_CTOR,
    HOOK_VEHICLE_MODEL_INFO_GET_WHEEL_SIZE,
    HOOK_FIND_TEXTURE_CB,
    HOOK_USE_COMMON_VEHICLE_TEX_DICATIONARY,
    HOOK_STOP_USING_COMMON_VEHICLE_TEX_DICATIONARY,
    HOOK_VEHICLE_MODEL_INFO_SET_ANIM_FILE,
    HOOK_HIDE_DAMAGED_ATOMIC_CB,
    HOOK_HIDE_ALL_COMPONENTS_ATOMIC_CB,
    HOOK_SET_ATOMIC_RENDERER_CB_HELI,
    HOOK_VEHICLE_MODEL_INFO_SET_ATOMIC_RENDER_CALLBACKS,
    HOOK_SET_ATOMIC_FLAG_CB,
    HOOK_CLEAR_ATOMIC_FLAG_CB,
    HOOK_GET_OK_AND_DAMAGED_ATOMIC_CB,
    HOOK_VEHICLE_MODEL_INFO_SET_VEHICLE_COMPONENT_FLAGS,
    HOOK_CHOOSE_COMPONENT_GLOBAL,
    HOOK_SET_EDITABLE_MATERIALS_CB_ATOMIC,
    HOOK_SET_EDITABLE_MATERIALS,
    HOOK_VEHICLE_MODEL_INFO_CHOOSE_VEHICLE_COLOUR,
    HOOK_GET_MAT_FX_EFFECT_MATERIAL_CB,
    HOOK_SET_ENV_MAP_COEFF_CB,
    HOOK_VEHICLE_MODEL_INFO_SCALAR_DELETING_DESTRUCTOR,
    HOOK_SET_ENVIRONMENT_MAP_ATOMIC_CB,
    HOOK_SET_ENV_MAP_COEFF_ATOMIC_CB,
    HOOK_VEHICLE_MODEL_INFO_DISABLE_ENV_MAP,
    HOOK_VEHICLE_MODEL_INFO_SET_ENV_MAP_COEFF,
    HOOK_VEHICLE_MODEL_INFO_INIT,
    HOOK_VEHICLE_MODEL_INFO_CONVERT_ANIM_FILE_INDEX,
    HOOK_SET_ATOMIC_RENDERER_CB,
    HOOK_SET_ATOMIC_RENDERER_CB_REAL_HELI,
    HOOK_SET_ATOMIC_RENDERER_CB_PLANE,
    HOOK_SET_ATOMIC_RENDERER_CB_BOAT,
    HOOK_SET_ATOMIC_RENDERER_CB_TRAIN,
    HOOK_VEHICLE_MODEL_INFO_GET_WHEEL_POSN,
    HOOK_VEHICLE_MODEL_INFO_GET_ORIGINAL_COMP_POSITION,
    HOOK_VEHICLE_MODEL_INFO_CHOOSE_COMPONENT,
    HOOK_VEHICLE_MODEL_INFO_CHOOSE_SECOND_COMPONENT,
    HOOK_LOAD_ENVIRONMENT_MAPS,
    HOOK_STORE_ATOMIC_USED_MATERIALS_CB,
    HOOK_COLLAPSE_FRAMES_CB,
    HOOK_ASSIGN_REMAP_TXD,
    HOOK_VEHICLE_MODEL_INFO_SET_CAR_CUSTOM_PLATE,
    HOOK_SHUTDOWN_LIGHT_TEXTURE,
    HOOK_MOVE_OBJECTS_CB,
    HOOK_SHUTDOWN_ENVIRONMENT_MAPS,
    HOOK_VEHICLE_MODEL_INFO_SET_RENDER_PIPELINES,
    HOOK_SET_DIRT_TEXTURES,
    HOOK_SET_ENVIRONMENT_MAP_CB,
    HOOK_VEHICLE_MODEL_INFO_REDUCE_MATERIALS_IN_VEHICLE,
    HOOK_VEHICLE_MODEL_INFO_PREPROCESS_HIERARCHY,
    HOOK_VEHICLE_MODEL_INFO_SET_CLUMP,
    HOOK_VEHICLE_MODEL_INFO_CREATE_INSTANCE,
    HOOK_VEHICLE_MODEL_INFO_DELETE_RW_OBJECT,
    HOOK_SETUP_COMMON_DATA,
    HOOK_LOAD_VEHICLE_UPGRADES,
    HOOK_LOAD_VEHICLE_COLOURS,
];

/// `CVehicleStructure::operator new(size)` (0x4C9570, cdecl; not in the catalogue: the head of the pool `New` 0x4C94C0's
/// extent, CAT-12, so a phase B native): `ECX = CVehicleModelInfo::CVehicleStructure::m_pInfoPool` ([0xB4E680]), then
/// `New()` (0x4C94C0); the size is not read.
#[sa_core::native(addr = 0x4C9570, conv = cdecl, name = "CVehicleStructure::operator new")]
pub fn vehicle_structure_operator_new(_size: u32) -> GPtr<u8> {
    vehicle_structure_pool_new(GPtr::<GPtr<u8>>::from_addr(0xB4E680).read())
}
