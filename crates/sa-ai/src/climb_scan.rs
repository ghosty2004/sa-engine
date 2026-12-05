//! `CTaskSimpleClimb::ScanToGrab` (0x67FD30) and `ScanToGrabSectorList<CPtrListSingleLink<CPhysical*>>` (0x67DE10),
//! reached by every player jump through `TestForClimb`, and the stand-up / vault tests built on them. Both scan
//! entries are SecuROM stubs (`jmp` into the 0x401000 fragment area, which jumps back); the hooks sit on the stubs.
//! Ported from the 1.0 US bytes; gta-reversed (`TaskSimpleClimb.cpp`) as a reading aid. x87 arithmetic follows the
//! original's instruction order.

use sa_core::abi::HookReg;
use sa_core::bindings::atexit as crt_atexit;
use sa_core::bindings::matrix_assign;
use sa_core::bindings::matrix_invert_59bdd0 as matrix_invert;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::matrix_set_translate_only;
use sa_core::bindings::vector_magnitude;
use sa_core::field::copy3;
use sa_core::mem::{GPtr, Global};
use sa_core::pools::MODEL_INFO_PTRS;
use sa_core::rdata;
use sa_core::view::{OrNull, View};
use sa_core::views::{Entity, EntityFlags, Matrix, Physical, PhysicalFlags, Vector};
use sa_core::{hook, orig};
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::entity_get_bound_centre;
use sa_world::bindings::entity_get_col_model;
use sa_world::bindings::matrix_dtor;
use sa_world::bindings::placeable_allocate_matrix;
use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::process_col_models as collision_process_col_models;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use sa_world::bindings::vector_sub;
use sa_world::bindings::world_clear_scan_codes;
use sa_world::views::{Ped, Vehicle, VehicleKind};

use crate::climb_test::{AT_EDGE_OFFSET_HORZ, AT_EDGE_OFFSET_VERT};
use crate::common::*;
use crate::views::{PedIntelligence, TaskSimpleClimb};

orig! {
    /// `CTaskSimpleClimb::CreateColModel()` (0x67A890)
    fn climb_create_col_model() -> u8 = cdecl 0x67A890 => unported;
    /// `SurfaceInfos_c::CanClimb(surface)` (0x55EA10) on `g_surfaceInfos` (0xB79538)
    fn surface_can_climb(s: GPtr<u8>, surface: u32) -> u8 = thiscall 0x55EA10 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `CTaskSimpleClimb::ms_ClimbColModel`, `ms_StandUpColModel`, `ms_VaultColModel`, `ms_FindEdgeColModel`
    /// (`CColModel`s: bound centre +0x18, radius +0x24, collision data +0x2C).
    pub static CLIMB_COL_MODEL @ 0xC19518: [u32; 12] = [0; 12];
    pub static STAND_UP_COL_MODEL @ 0xC19548: [u32; 12] = [0; 12];
    pub static VAULT_COL_MODEL @ 0xC19578: [u32; 12] = [0; 12];
    pub static FIND_EDGE_COL_MODEL @ 0xC195A8: [u32; 12] = [0; 12];
    /// The function-static `CMatrix` of `ScanToGrabSectorList` and its init guard (bit 0); its `atexit`
    /// destructor is 0x8569A0.
    pub static EDGE_MATRIX @ 0xC195E8: [u32; 18] = [0; 18];
    pub static EDGE_MATRIX_GUARD @ 0xC19630: u32 = 0;
}

const FLAT_NORMAL_LIMIT: Global<f32> = rdata::ONE_TWENTIETH;
const FLAT_NORMAL_LIMIT_BELOW: Global<f32> = rdata::MINUS_ONE_TWENTIETH;
const MIN_FACING_DOT: Global<f32> = rdata::THREE_TENTHS;
const MAX_TRAIN_SPEED: Global<f32> = rdata::ONE_TENTH;
const GRAB_REACH: Global<f32> = rdata::TEN;
const SECTORS_PER_UNIT: Global<f32> = rdata::ONE_FIFTIETH;
const SECTOR_GRID_CENTRE: Global<f32> = rdata::SIXTY;

/// `CWorld::m_aTempColPts` (`CColPoint`s: point +0, normal +0x10, piece +0x21, surface +0x23).
const TEMP_COL_POINTS: usize = 0xB9_ACD0;
/// `CWorld::ms_nCurrentScanCode`
const SCAN_CODE: usize = 0xB7_CD78;
/// `CWorld::ms_aSectors` (120 x 120, 8 bytes) and `ms_aRepeatSectors` (16 x 16, 12 bytes: vehicles +0, peds +4,
/// objects +8)
const SECTORS: usize = 0xB7_D0B8;
const REPEAT_SECTORS: usize = 0xB9_92B8;
/// `g_surfaceInfos`
const SURFACE_INFOS: usize = 0xB7_9538;
const ATEXIT_EDGE_MATRIX_DTOR: u32 = 0x85_69A0;

const ENTITY_TYPE_BUILDING: u8 = 1;
const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_OBJECT: u8 = 4;
const ENTITY_TYPE_LAST_MOVABLE: u8 = 5;
/// What the sector scan returns for a contact that blocks the climb (not an entity).
const BLOCKED: usize = 1;
const SECTOR_MAX: i32 = 0x77;
const STAT_MOD_FAT: u32 = 0;

fn buf(v: &mut [u32]) -> GPtr<u8> {
    GPtr::from_raw(v.as_mut_ptr()).cast()
}

fn col_point() -> GPtr<u8> {
    GPtr::from_addr(TEMP_COL_POINTS)
}

fn col_point_position() -> Vector {
    col_point().into()
}

fn col_point_normal() -> Vector {
    col_point().byte_add(0x10).into()
}

fn col_point_piece() -> u8 {
    rd::<u8>(col_point(), 0x21)
}

fn col_point_surface() -> u8 {
    rd::<u8>(col_point(), 0x23)
}

fn edge_matrix() -> Matrix {
    EDGE_MATRIX.place()
}

/// Restores a boat's sphere count (word at `colData +0`), saved as a signed word (`-1`: nothing saved).
fn restore_spheres(entity: Entity, saved: i16) {
    if entity.info().kind().get() == ENTITY_TYPE_VEHICLE && saved > -1 {
        let col = entity_get_col_model(entity.ptr());
        wr::<i16>(rd::<GPtr<u8>>(col, 0x2C), 0, saved);
    }
}

/// The hit normal leaves the near-flat window on this axis (ordered above, or below).
fn out_of_window(v: f32) -> bool {
    !x(v).fcom(x(FLAT_NORMAL_LIMIT.get())).test_any(0x41) || !x(v).fcom(x(FLAT_NORMAL_LIMIT_BELOW.get())).test_parity(0x05)
}

/// Both normal axes x / y inside the near-flat window.
fn flat_hit() -> bool {
    let normal = col_point_normal();
    !out_of_window(normal.x().read()) && !out_of_window(normal.y().read())
}

/// The facing test of a steep hit: `d = hit - pedPos`; when `d.y n.y + d.x n.x + n.z * 0 < 0` the normal's x / y
/// (stored) and z (kept in ST0) are reversed; passes when `n . forward` is above the minimum (ordered). Returns the
/// angle `atan2(-n.x, n.y)` (reversed values) on a pass.
fn facing_angle(ped: Ped) -> Option<f32> {
    let normal = col_point_normal();
    let mut n = [normal.x().read(), normal.y().read(), normal.z().read()];
    let matrix = ped.matrix().read().or_null();
    let mut d = [0u32; 3];
    let dp = buf(&mut d);
    let r = vector_sub(dp, col_point(), ped.position().ptr());
    copy3(dp, r);
    let (dx, dy) = (f32::from_bits(d[0]), f32::from_bits(d[1]));
    let zero = rdata::ZERO.get();
    let t = x(dy).fmul_m(n[1]).fadd(x(dx).fmul_m(n[0])).fadd(x(n[2]).fmul_m(zero));
    let mut nz = x(n[2]);
    if !t.fcom(x(zero)).test_parity(0x05) {
        let reverse = rdata::MINUS_ONE.get();
        n[0] = x(n[0]).fmul_m(reverse).to_f32();
        n[1] = x(n[1]).fmul_m(reverse).to_f32();
        nz = nz.fmul_m(reverse);
    }
    let forward = matrix.forward();
    let dot = x(n[1])
        .fmul_m(forward.y().read())
        .fadd(nz.fmul_m(forward.z().read()))
        .fadd(x(n[0]).fmul_m(forward.x().read()));
    if dot.fcom(x(MIN_FACING_DOT.get())).test_any(0x41) {
        return None;
    }
    Some(x(n[0]).fchs().fpatan(x(n[1])).to_f32())
}

/// A sector coordinate: `v * 0.02 + 60` stored as a double, CRT `floor`, `_ftol`.
fn sector_of(v: X87) -> i32 {
    let t = v.fmul_m(SECTORS_PER_UNIT.get()).fadd_m(SECTOR_GRID_CENTRE.get());
    ftol32(X87::from_f64_exact(sa_world::physical::base::floor_f64(t.to_f64())))
}

/// Writes a position through the ped's matrix (+0x30) or its placement (+4).
fn set_position(ped: Ped, v: [u32; 3]) {
    let d = ped.position();
    d.x().write(f32::from_bits(v[0]));
    d.y().write(f32::from_bits(v[1]));
    d.z().write(f32::from_bits(v[2]));
}

/// The edge point for a stand-up / vault test: the point moved by the at-edge offsets along the angle and up,
/// each stored as f32 (the horizontal offset loaded for each axis, as the original does).
fn edge_point(point: Vector, a: f32) -> [f32; 3] {
    [
        x(point.x().read()).fsub(x(a).fsin().fmul_m(AT_EDGE_OFFSET_HORZ.get())).to_f32(),
        x(a).fcos().fmul_m(AT_EDGE_OFFSET_HORZ.get()).fadd_m(point.y().read()).to_f32(),
        x(AT_EDGE_OFFSET_VERT.get()).fadd_m(point.z().read()).to_f32(),
    ]
}

/// `ScanToGrab(ped, &tmp, &angle, &surface, false, standUp, vault, &edge)` with the original's scratch outputs
/// (it points the angle and surface outputs at its own argument slots).
fn scan_edge(ped: Ped, edge: &mut [f32; 3], stand_up: u32, vault: u32) -> GPtr<u8> {
    let mut tmp = [0u32; 3];
    let mut slots = [0u32; 2];
    let sp = buf(&mut slots);
    TaskSimpleClimb::scan_to_grab(
        ped,
        buf(&mut tmp).into(),
        sp.cast(),
        sp.byte_add(4),
        0,
        stand_up,
        vault,
        GPtr::from_raw(edge.as_mut_ptr()).cast(),
    )
}

#[hook]
impl TaskSimpleClimb {
    /// Used for the building, object and vehicle lists alike.
    ///
    /// First call: the function-static edge `CMatrix` is constructed (attach fields zeroed, `atexit`).
    /// `swimming` = `GetTaskSwim() != null`; the player when not swimming gets `muscle =
    /// ftol(GetFatAndMuscleModifier(0))`, else 0. The scan model is the climb model (stand-up / vault models for
    /// those scans), its bound centre through the ped matrix. Every list entity not yet scanned that uses collision
    /// and is a building, an object (static, static waiting for collision or without collision force, and not of
    /// infinite mass) or a vehicle (stand-up / vault scans; a swimming ped and a boat; a train moving slower than
    /// 0.1) whose bound spheres overlap (strictly) is tested with `ProcessColModels` (a boat's spheres are hidden
    /// meanwhile and restored). On contact: stand-up / vault scans return the entity; sphere piece 0 returns 1
    /// ("blocked"); pieces 1..3, a hit too low (not above the climb point and in front), an unclimbable surface,
    /// pieces 4 / 10 / 16 and the strength-limited 5 / 11 / 17, 6 / 12 / 18 are rejected: 1 for pieces 0..4 and
    /// 10, otherwise the next entity. A kept hit becomes the grab point (flat normal: the ped's heading; steep: the
    /// facing test), then the find-edge model at the hit point refines it (flat: position and surface only).
    /// Returns the last entity grabbed.
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x67DE10, conv = cdecl, name = "CTaskSimpleClimb::ScanToGrabSectorList<CPtrListSingleLink<CPhysical*>>",
           expect = "E9 D2 44 D8 FF 83 EC 68",
           route = "L2", hazards = "x87-transcendental,heap-writes,entry-protection-read",
           recs = "grove-walk", note = "SecuROM stub entry; fpatan; temporarily zeroes a boat's sphere count")]
    pub fn scan_to_grab_sector_list(
        list: GPtr<u8>,
        ped: Ped,
        pos: Vector,
        angle: GPtr<f32>,
        surface: GPtr<u8>,
        launch: u32,
        stand_up: u32,
        vault: u32,
    ) -> GPtr<u8> {
        if EDGE_MATRIX_GUARD.get() & 1 == 0 {
            EDGE_MATRIX_GUARD.set(EDGE_MATRIX_GUARD.get() | 1);
            edge_matrix().attach_matrix().write(GPtr::NULL);
            wr::<u32>(edge_matrix().owns_attached_matrix().ptr(), 0, 0);
            crt_atexit(ATEXIT_EDGE_MATRIX_DTOR);
        }
        let (launch, stand_up, vault) = (launch as u8 != 0, stand_up as u8 != 0, vault as u8 != 0);
        let mut result = GPtr::<u8>::NULL;
        let swimming = PedIntelligence::of(ped).get_task_swim().is_some();
        let mut muscle = 0i32;
        if !ped.player_data().read().is_null() && PedIntelligence::of(ped).get_task_swim().is_none() {
            muscle = ftol32(X87::from_f64_exact(stats_get_fat_and_muscle_modifier(STAT_MOD_FAT)));
        }
        let model = if stand_up {
            STAND_UP_COL_MODEL.ptr().cast::<u8>()
        } else if vault {
            VAULT_COL_MODEL.ptr().cast::<u8>()
        } else {
            CLIMB_COL_MODEL.ptr().cast::<u8>()
        };
        let mut centre = [0u32; 3];
        let centre_p = buf(&mut centre);
        let r = matrix_mul_vec(centre_p.cast::<u8>(), ped.matrix().read().into(), model.byte_add(0x18));
        copy3(centre_p, r);
        let radius = rd::<f32>(model, 0x24);
        let mut node = rd::<GPtr<u8>>(list, 0);
        while !node.is_null() {
            let entity = Entity::from(rd::<GPtr<u8>>(node, 0));
            node = rd::<GPtr<u8>>(node, 4);
            let code = g::<u16>(SCAN_CODE).read();
            if entity.scan_code().read() == code {
                continue;
            }
            entity.scan_code().write(code);
            if !entity.flags().byte_intersects(EntityFlags::USES_COLLISION) {
                continue;
            }
            let kind = entity.info().kind().get();
            let mut take = kind == ENTITY_TYPE_BUILDING;
            if kind == ENTITY_TYPE_OBJECT {
                let flags = entity.flags().read();
                let physical: Physical = entity.downcast();
                if (flags.contains(EntityFlags::IS_STATIC)
                    || flags.contains(EntityFlags::IS_STATIC_WAITING_FOR_COLLISION)
                    || physical.physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE))
                    && !physical.physical_flags().byte_intersects(PhysicalFlags::INFINITE_MASS)
                {
                    take = true;
                }
            } else if kind == ENTITY_TYPE_VEHICLE {
                let vehicle: Vehicle = entity.downcast();
                if stand_up || vault || (swimming && vehicle.sub_kind().read() == VehicleKind::Boat) {
                    take = true;
                } else if vehicle.sub_kind().read() == VehicleKind::Train {
                    let speed = X87::from_f64_exact(vector_magnitude(vehicle.move_speed().ptr().cast()));
                    take = !speed.fcom(x(MAX_TRAIN_SPEED.get())).test_parity(0x05);
                }
            }
            if !take {
                continue;
            }
            let mut bound = [0u32; 3];
            let bound_centre = Vector::from(entity_get_bound_centre(entity.ptr(), buf(&mut bound)));
            let dx = x(f32::from_bits(centre[0])).fsub_m(bound_centre.x().read());
            let dy = x(f32::from_bits(centre[1])).fsub_m(bound_centre.y().read());
            let dz = x(f32::from_bits(centre[2])).fsub_m(bound_centre.z().read());
            let distance = dx.fmul(dx).fadd(dz.fmul(dz)).fadd(dy.fmul(dy)).fsqrt();
            let info = MODEL_INFO_PTRS
                .ptr()
                .cast::<GPtr<u8>>()
                .wrapping_index(i32::from(entity.model_index().read() as i16))
                .read();
            let reach = x(rd::<f32>(rd::<GPtr<u8>>(info, 0x14), 0x24)).fadd_m(radius);
            if reach.fcom(distance).test_any(0x41) {
                continue;
            }
            let mut saved: i16 = -1;
            if kind == ENTITY_TYPE_VEHICLE && entity.downcast::<Vehicle>().sub_kind().read() == VehicleKind::Boat {
                saved = rd::<i16>(rd::<GPtr<u8>>(entity_get_col_model(entity.ptr()), 0x2C), 0);
                wr::<i16>(rd::<GPtr<u8>>(entity_get_col_model(entity.ptr()), 0x2C), 0, 0);
            }
            if entity.matrix().read().is_none() {
                placeable_allocate_matrix(entity.ptr());
                simple_transform_update_matrix(entity.placement().ptr(), entity.matrix().read().into());
            }
            let entity_matrix: GPtr<u8> = entity.matrix().read().into();
            let ped_matrix = ped.matrix().read();
            if collision_process_col_models(
                ped_matrix.into(),
                model,
                entity_matrix,
                entity_get_col_model(entity.ptr()),
                col_point(),
                GPtr::NULL,
                GPtr::NULL,
                0,
            ) > 0
            {
                if stand_up || vault {
                    restore_spheres(entity, saved);
                    return entity.ptr();
                }
                let hit = col_point_position();
                let rel = [
                    x(hit.x().read()).fsub_m(pos.x().read()).to_f32(),
                    x(hit.y().read()).fsub_m(pos.y().read()).to_f32(),
                    x(hit.z().read()).fsub_m(pos.z().read()).to_f32(),
                ];
                let piece = col_point_piece();
                if piece == 0 {
                    restore_spheres(entity, saved);
                    return GPtr::from_addr(BLOCKED);
                }
                let mut reject = matches!(piece, 1..=3);
                if !reject && !x(hit.z().read()).fcom(x(pos.z().read())).test_parity(0x41) {
                    let forward = ped_matrix.or_null().forward();
                    let dot = x(rel[2])
                        .fmul_m(forward.z().read())
                        .fadd(x(rel[1]).fmul_m(forward.y().read()))
                        .fadd(x(rel[0]).fmul_m(forward.x().read()));
                    reject = !dot.fcom(x(rdata::ZERO.get())).c0();
                }
                if !reject {
                    reject = surface_can_climb(GPtr::from_addr(SURFACE_INFOS), u32::from(col_point_surface())) == 0
                        || matches!(piece, 4 | 0xA | 0x10);
                }
                if !reject && !(launch && muscle < 1) {
                    reject = matches!(piece, 5 | 0xB | 0x11);
                    if !reject && muscle >= 1 && !(launch && muscle < 2) {
                        reject = matches!(piece, 6 | 0xC | 0x12);
                    }
                }
                if reject {
                    restore_spheres(entity, saved);
                    if matches!(piece, 0..=4 | 0xA) {
                        return GPtr::from_addr(BLOCKED);
                    }
                    continue;
                }
                if flat_hit() {
                    copy3(pos.ptr(), col_point());
                    angle.write(ped.current_rotation().read());
                    surface.write(col_point_surface());
                    result = entity.ptr();
                } else if let Some(a) = facing_angle(ped) {
                    copy3(pos.ptr(), col_point());
                    angle.write(a);
                    surface.write(col_point_surface());
                    result = entity.ptr();
                }
                let edge = edge_matrix();
                matrix_assign(edge.ptr(), ped.matrix().read().into());
                let hit = col_point_position();
                matrix_set_translate_only(edge.ptr(), hit.x().read(), hit.y().read(), hit.z().read());
                let entity_col = entity_get_col_model(entity.ptr());
                let entity_matrix = placeable_get_matrix(entity.ptr());
                if collision_process_col_models(
                    edge.ptr(),
                    FIND_EDGE_COL_MODEL.ptr().cast(),
                    entity_matrix,
                    entity_col,
                    col_point(),
                    GPtr::NULL,
                    GPtr::NULL,
                    0,
                ) > 0
                {
                    if flat_hit() {
                        copy3(pos.ptr(), col_point());
                        surface.write(col_point_surface());
                    } else if let Some(a) = facing_angle(ped) {
                        copy3(pos.ptr(), col_point());
                        result = entity.ptr();
                        angle.write(a);
                        surface.write(col_point_surface());
                    }
                }
            }
            restore_spheres(entity, saved);
        }
        result
    }

    /// Creates the climb models when missing. With `ped_position` the ped is moved there for the scan (through
    /// `fld` / `fstp`). `climbPos = pos + forward * 10`. Over the sectors the climb model's bound sphere touches
    /// (after `AdvanceCurrentScanCode`): buildings, then repeat-sector objects, else vehicles; a 1 ("blocked") from
    /// either returns null at once (without restoring the position); a hit returns at once for stand-up / vault
    /// scans (position restored), else is remembered (the later one wins). The position is restored; a remembered
    /// vehicle, ped or object turns `climbPos` into its local space (`Invert(matrix) * climbPos`, allocating the
    /// matrix when missing) and subtracts its heading `atan2(-fwd.x, fwd.y)` from `climbAngle`.
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x67FD30, conv = cdecl, name = "CTaskSimpleClimb::ScanToGrab",
           expect = "90 E9 06 13 D8 FF",
           route = "L2", hazards = "x87-transcendental,heap-writes,entry-protection-read",
           recs = "grove-walk", note = "SecuROM stub entry; floor / _ftol sector bounds; fpatan")]
    pub fn scan_to_grab(
        ped: Ped,
        pos: Vector,
        angle: GPtr<f32>,
        surface: GPtr<u8>,
        launch: u32,
        stand_up: u32,
        vault: u32,
        ped_position: GPtr<u8>,
    ) -> GPtr<u8> {
        if rd::<u32>(CLIMB_COL_MODEL.ptr().cast(), 0x2C) == 0 {
            climb_create_col_model();
        }
        let p = ped.position();
        let saved = [p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits()];
        if !ped_position.is_null() {
            let over = Vector::from(ped_position);
            let v = [
                x(over.x().read()).to_f32().to_bits(),
                x(over.y().read()).to_f32().to_bits(),
                x(over.z().read()).to_f32().to_bits(),
            ];
            set_position(ped, v);
        }
        copy3(pos.ptr(), ped.position().ptr());
        let forward = ped.matrix().read().or_null().forward();
        let reach = GRAB_REACH.get();
        pos.x().write(x(forward.x().read()).fmul_m(reach).fadd_m(pos.x().read()).to_f32());
        pos.y().write(x(forward.y().read()).fmul_m(reach).fadd_m(pos.y().read()).to_f32());
        pos.z().write(x(forward.z().read()).fmul_m(reach).fadd_m(pos.z().read()).to_f32());
        let mut pt = [0u32; 3];
        matrix_mul_vec(buf(&mut pt), ped.matrix().read().into(), CLIMB_COL_MODEL.ptr().cast::<u8>().byte_add(0x18));
        let (px, py) = (f32::from_bits(pt[0]), f32::from_bits(pt[1]));
        let r = rd::<f32>(CLIMB_COL_MODEL.ptr().cast(), 0x24);
        let start_x = sector_of(x(px).fsub_m(r));
        let start_y = sector_of(x(py).fsub_m(r));
        let end_x = sector_of(x(r).fadd_m(px));
        let end_y = sector_of(x(r).fadd_m(py));
        let code = g::<u16>(SCAN_CODE);
        if code.read() == 0xFFFF {
            world_clear_scan_codes();
            code.write(1);
        } else {
            code.write(code.read() + 1);
        }
        let decides = stand_up as u8 != 0 || vault as u8 != 0;
        let mut collided = GPtr::<u8>::NULL;
        let mut sy = start_y;
        while sy <= end_y {
            let mut sx = start_x;
            while sx <= end_x {
                let cy = sy.clamp(0, SECTOR_MAX);
                let cx = sx.clamp(0, SECTOR_MAX);
                let sector: GPtr<u8> = GPtr::from_addr(SECTORS + ((cy * 0x78 + cx) as usize) * 8);
                let repeat: GPtr<u8> =
                    GPtr::from_addr(REPEAT_SECTORS + ((((sy & 0xF) << 4) + (sx & 0xF)) as usize) * 12);
                let r1 = Self::scan_to_grab_sector_list(sector, ped, pos, angle, surface, launch, stand_up, vault);
                let mut r2 =
                    Self::scan_to_grab_sector_list(repeat.byte_add(8), ped, pos, angle, surface, launch, stand_up, vault);
                if r2.is_null() {
                    r2 = Self::scan_to_grab_sector_list(repeat, ped, pos, angle, surface, launch, stand_up, vault);
                }
                if r1.addr() == BLOCKED || r2.addr() == BLOCKED {
                    return GPtr::NULL;
                }
                let found = if r2.is_null() { r1 } else { r2 };
                if !found.is_null() {
                    if decides {
                        if !ped_position.is_null() {
                            set_position(ped, saved);
                        }
                        return found;
                    }
                    collided = found;
                }
                sx += 1;
            }
            sy += 1;
        }
        if !ped_position.is_null() {
            set_position(ped, saved);
        }
        if let Some(entity) = Option::<Entity>::from(collided) {
            let kind = entity.info().kind().get();
            if kind > ENTITY_TYPE_BUILDING && kind < ENTITY_TYPE_LAST_MOVABLE {
                if entity.matrix().read().is_none() {
                    placeable_allocate_matrix(entity.ptr());
                    simple_transform_update_matrix(entity.placement().ptr(), entity.matrix().read().into());
                }
                let mut inverse = [0u32; 18];
                let inverse_p = buf(&mut inverse);
                let im = matrix_invert(inverse_p, entity.matrix().read().into());
                let mut out = [0u32; 3];
                let o = matrix_mul_vec(buf(&mut out), im, pos.ptr());
                copy3(pos.ptr(), o);
                matrix_dtor(inverse_p);
                let heading = match entity.matrix().read() {
                    None => x(entity.placement().heading().read()),
                    Some(m) => x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read())),
                };
                angle.write(x(angle.read()).fsub(heading).to_f32());
            }
        }
        collided
    }

    /// False when the climb entity is a vehicle; otherwise true when a vault scan from the edge point
    /// (`ScanToGrab(..., false, false, true, &edge)`) finds nothing. The edge point is computed first.
    #[hook(addr = 0x6804D0, conv = thiscall, name = "CTaskSimpleClimb::TestForVault",
           expect = "83 EC 18 D9 44 24 24 8B",
           route = "L2", hazards = "x87-transcendental,ax-al-return", recs = "grove-walk",
           note = "fsin / fcos")]
    pub fn test_for_vault(self, ped: Ped, point: Vector, angle: f32) -> u8 {
        let mut edge = edge_point(point, angle);
        if self.climb_entity().get().info().kind().get() == ENTITY_TYPE_VEHICLE {
            return 0;
        }
        u8::from(scan_edge(ped, &mut edge, 0, 1).is_null())
    }

    /// True when a stand-up scan from the edge point (`ScanToGrab(..., false, true, false, &edge)`) finds nothing.
    #[hook(addr = 0x680570, conv = thiscall, name = "CTaskSimpleClimb::TestForStandUp",
           expect = "83 EC 18 D9 44 24 24 8B",
           route = "L2", hazards = "x87-transcendental,ax-al-return", recs = "grove-walk",
           note = "fsin / fcos")]
    pub fn test_for_stand_up(self, ped: Ped, point: Vector, angle: f32) -> u8 {
        let mut edge = edge_point(point, angle);
        u8::from(scan_edge(ped, &mut edge, 1, 0).is_null())
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_CLIMB_SCAN_TO_GRAB_SECTOR_LIST,
    HOOK_TASK_SIMPLE_CLIMB_SCAN_TO_GRAB,
    HOOK_TASK_SIMPLE_CLIMB_TEST_FOR_VAULT,
    HOOK_TASK_SIMPLE_CLIMB_TEST_FOR_STAND_UP,
];
