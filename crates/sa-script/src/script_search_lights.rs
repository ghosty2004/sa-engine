//! `CTheScripts::ProcessAllSearchLights` (batch `mvpk-script-2`): the script search lights' movement toward their
//! targets and the orientation of their tower and bulb objects. Ported from the 1.0 US bytes (gta-reversed
//! `TheScripts.cpp` as a reading aid; the bytes win). Unverified (docs/verify/HOWTO.md).
//!
//! `tScriptSearchlight` (0x7C bytes, 8 at 0xA94D68): +0 used, +3 state (bit 7 active, low bits the mode 1..4),
//! +0x14 the current point, +0x28 target A, +0x34 target B, +0x40 speed, +0x48 the followed entity, +0x50 the bulb
//! object, +0x54 the tower object.
#![allow(clippy::unreadable_literal)]

use sa_core::view::View;
use sa_core::views::Vector;
use crate::views::ScriptSearchlightFlags;
use crate::views::ScriptSearchlight;
use sa_core::views::Entity;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

/// `CTheScripts::ScriptSearchLightArray` (0xA94D68, 8 of 0x7C)
const SEARCH_LIGHTS: usize = 0xA94D68;

use sa_world::bindings::entity_update_rw_frame;
use sa_core::bindings::matrix_rotate_z;
use sa_core::bindings::matrix_update_rw_matrix;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::simple_transform_update_rw_matrix;
use sa_core::bindings::matrix_set_rotate_x;

use sa_core::field::rd;
use sa_core::field::wr;
use sa_math::fpu::x;
use sa_world::world::common::entity_pos;

/// One light's movement toward `target` (read at `t`); returns true when it arrived (the distance not above the
/// speed: the current point = the target, re-read).
fn search_light_move(sl: ScriptSearchlight, t: Vector) -> bool {
    let d = [
        x(t.x().read()).fsub_m(sl.target().x().read()).to_f32(),
        x(t.y().read()).fsub_m(sl.target().y().read()).to_f32(),
        x(t.z().read()).fsub_m(sl.target().z().read()).to_f32(),
    ];
    let len = x(d[2]).fmul_m(d[2]).fadd(x(d[1]).fmul_m(d[1])).fadd(x(d[0]).fmul_m(d[0])).fsqrt();
    if len.fcom(x(sl.path_speed().read())).test_parity(0x41) {
        let mut v = d;
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(v.as_mut_ptr()).cast()));
        let speed = x(sl.path_speed().read());
        let s = [x(v[0]).fmul(speed).to_f32(), x(v[1]).fmul(speed).to_f32(), speed.fmul_m(v[2]).to_f32()];
        for (i, si) in s.iter().enumerate() {
            let o = 0x14 + 4 * i as isize;
            wr::<f32>(sl.ptr(), o, x(*si).fadd_m(rd::<f32>(sl.ptr(), o)).to_f32());
        }
        return false;
    }
    for i in 0..3 {
        wr::<u32>(sl.ptr(), 0x14 + 4 * i, rd::<u32>(t.ptr(), 4 * i));
    }
    true
}

/// One object's orientation: `SetRotateX(pitch)`, `RotateZ(heading)`, matrix position += `base`, then its RW matrix
/// (when it has an RW object: `CMatrix::UpdateRwMatrix` or, without a matrix, `CSimpleTransform::UpdateRwMatrix`)
/// and `UpdateRwFrame`. The matrix (+0x14) is used without a NULL check (original).
fn search_light_orient(obj: Entity, pitch: u32, heading: u32, base: [f32; 3]) {
    matrix_set_rotate_x(obj.matrix().get().ptr(), f32::from_bits(pitch));
    matrix_rotate_z(obj.matrix().get().ptr(), f32::from_bits(heading));
    let m = obj.matrix().get();
    for (i, b) in base.iter().enumerate() {
        let o = 0x30 + 4 * i as isize;
        wr::<f32>(m.ptr(), o, x(*b).fadd_m(rd::<f32>(m.ptr(), o)).to_f32());
    }
    let rw = obj.rw_object().read();
    if !rw.is_null() {
        let rwm = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let mat = obj.matrix().get().ptr();
        if mat.is_null() {
            simple_transform_update_rw_matrix(obj.placement().ptr(), rwm);
        } else {
            matrix_update_rw_matrix(mat, rwm);
        }
    }
    entity_update_rw_frame(obj);
}

/// `CTheScripts::ProcessAllSearchLights()` (0x4939F0, cdecl). x87 (FSQRT, FPATAN). For each of the 8 lights that is
/// used and active (state bit 7):
///
/// - Mode 1: move toward target A; arrived → state 0x82. Mode 2: toward target B; arrived → state 0x81. Mode 3:
///   toward the followed entity's position (no state change). Mode 4: toward target A; arrived → state 0x80 and target
///   A and the speed zeroed. Moving: `d = f32(target - current)` per component, `sqrt(dz² + dy² + dx²)` above the speed
///   (or NaN) → `Normalise(d)`, current += f32(d * speed) per component; else current = target.
/// - Then, with a tower object (+0x54): `d = Normalise(f32(current - tower position))`, `heading = f32 fpatan(-d.x,
///   d.y)`, `pitch = f32 fpatan(d.z, sqrt(d.x² + d.y²))`; the tower's matrix position is saved, then the tower and the
///   bulb (+0x50, no NULL check) get `SetRotateX(pitch)`, `RotateZ(heading)`, position += the saved position.
#[hook(addr = 0x4939f0, conv = cdecl, name = "CTheScripts::ProcessAllSearchLights", expect = "83 EC 60 53 55",
       route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
       note = "writes the light objects' matrices (heap)")]
#[allow(clippy::collapsible_match)]
pub fn the_scripts_process_all_search_lights() {
    for i in 0..8isize {
        let sl = ScriptSearchlight::from(GPtr::<u8>::from_addr(SEARCH_LIGHTS).byte_add(i * 0x7C));
        if sl.used().read_raw() == 0 {
            continue;
        }
        let st = sl.flags_3().read().bits();
        if (st as i8) >= 0 {
            continue;
        }
        match st & 0x7F {
            1 => {
                if search_light_move(sl, Vector::from(sl.path_coord1().ptr())) {
                    sl.flags_3().write(ScriptSearchlightFlags::from_bits_retain(0x82));
                }
            }
            2 => {
                if search_light_move(sl, Vector::from(sl.path_coord2().ptr())) {
                    sl.flags_3().write(ScriptSearchlightFlags::from_bits_retain(0x81));
                }
            }
            3 => {
                let e = sl.following_entity().ptr().cast::<GPtr<u8>>().read();
                search_light_move(sl, Vector::from(entity_pos(e)));
            }
            4 => {
                if search_light_move(sl, Vector::from(sl.path_coord1().ptr())) {
                    sl.flags_3().write(ScriptSearchlightFlags::from_bits_retain(0x80));
                    sl.path_coord1().x().write(0.0);
                    sl.path_coord1().y().write(0.0);
                    sl.path_coord1().z().write(0.0);
                    sl.path_speed().write(0.0);
                }
            }
            _ => {}
        }
        let tower = Entity::from(sl.bulb().ptr().cast::<GPtr<u8>>().read());
        if tower.is_null() {
            continue;
        }
        let tp = Vector::from(entity_pos(tower.ptr()));
        let mut d = [
            x(sl.target().x().read()).fsub_m(tp.x().read()).to_f32(),
            x(sl.target().y().read()).fsub_m(tp.y().read()).to_f32(),
            x(sl.target().z().read()).fsub_m(tp.z().read()).to_f32(),
        ];
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(d.as_mut_ptr()).cast()));
        let heading = x(d[0]).fchs().fpatan(x(d[1])).to_f32();
        let m = tower.matrix().get();
        let base = [m.pos().x().read(), m.pos().y().read(), m.pos().z().read()];
        let horiz = x(d[0]).fmul_m(d[0]).fadd(x(d[1]).fmul_m(d[1])).fsqrt();
        let pitch = x(d[2]).fpatan(horiz).to_f32();
        search_light_orient(tower, pitch.to_bits(), heading.to_bits(), base);
        search_light_orient(Entity::from(sl.housing().ptr().cast::<GPtr<u8>>().read()), pitch.to_bits(), heading.to_bits(), base);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_THE_SCRIPTS_PROCESS_ALL_SEARCH_LIGHTS];
