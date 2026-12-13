//! `Fx_c::TriggerGunshot` (batch `samp-render-3`), ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{g, k, rd};

use sa_core::bindings::fx_create_mat_from_vec;
use sa_world::bindings::placeable_allocate_matrix;
use crate::bindings::simple_transform_update_matrix;
use sa_world::bindings::fx_copy_parent_matrix as fx_system_copy_parent_matrix;
use crate::bindings::fx_create_system;
use crate::bindings::fx_play_and_kill as fx_system_play_and_kill;
use sa_world::bindings::multiply3x3_vm as multiply3x3_transposed;
use crate::bindings::fx_rw_matrix_create;
use crate::bindings::fx_rw_matrix_destroy;
use sa_world::world::common::CAM_VECTOR;
use sa_core::views::Entity;
use sa_core::view::View;
use sa_core::shared_globals::CAM_ENTITY;
use sa_stream::modelinfo::weapon::STR_GUNFLASH;

/// `g_fxMan` (0xA9AE80); the effect names "gunflash" (0x85A728) and "gunsmoke" (0x85A71C).
const FX_MAN: usize = 0xA9_AE80;
const GUNSMOKE: u32 = 0x85_A71C;

/// `Fx_c::TriggerGunshot(CEntity* entity, CVector& origin, CVector& target, bool doGunflash)` (0x4A0DE0, thiscall,
/// `ret 0x10`): nothing unless the squared distance from the camera, `(dz² + dx²) + dy²` (x87), is at most 1265.0f
/// (0x85A6E8; NaN passes). With an entity: the offset `origin - entity position` (f32 per axis) is turned into the
/// entity's frame by `Multiply3x3(offset, matrix)` (transposed; the matrix allocated and updated from the placement
/// when missing), and the parent matrix is the entity's RW object frame matrix (`rwObject->frame + 0x10`; no RW
/// object: nothing). Without one: a matrix from `FxRwMatrixCreate`, `CreateMatFromVec(matrix, origin, target)`,
/// the point (0, 0, 0). With a parent: with `doGunflash` a "gunflash" system, then a "gunsmoke" system at the point
/// (`CreateFxSystem(name, &point, parent, false)`), each, when created, `CopyParentMatrix()` (no entity only) and
/// `PlayAndKill()`. The created matrix is destroyed at the end.
#[hook(addr = 0x4A0DE0, conv = thiscall, name = "Fx_c::TriggerGunshot", expect = "A1 3C F0 B6 00",
       route = "L2", hazards = "heap-writes", recs = "weapon-combat",
       note = "creates FX systems from the FX pools")]
pub fn fx_trigger_gunshot(this: GPtr<u8>, entity: Entity, origin: GPtr<u8>, target: GPtr<u8>, gunflash: u32) {
    let m = CAM_ENTITY.ptr().cast::<u32>().read();
    let cam = if m != 0 { GPtr::<u8>::from_addr(m as usize + 0x30) } else { CAM_VECTOR.ptr().cast::<u8>() };
    let dx = X87::from_f32(rd::<f32>(cam, 0)).fsub_m(rd::<f32>(origin, 0));
    let dy = X87::from_f32(rd::<f32>(cam, 4)).fsub_m(rd::<f32>(origin, 4));
    let dz = X87::from_f32(rd::<f32>(cam, 8)).fsub_m(rd::<f32>(origin, 8));
    let sq = dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy));
    if !sq.fcom(X87::from_f32(k(0x441C_4000))).test_any(0x41) {
        return;
    }
    let fx = g::<u8>(FX_MAN);
    let mut point = [0f32; 3];
    let mut created = GPtr::<u8>::NULL;
    let parent = if !entity.is_null() {
        let mat = entity.matrix().get();
        let pos = if mat.is_null() { entity.ptr().byte_add(4) } else { mat.ptr().byte_add(0x30) };
        let mut v = [0f32; 3];
        for (i, o) in v.iter_mut().enumerate() {
            let off = 4 * i as isize;
            *o = X87::from_f32(rd::<f32>(origin, off)).fsub_m(rd::<f32>(pos, off)).to_f32();
        }
        if mat.is_null() {
            placeable_allocate_matrix(entity.into());
            simple_transform_update_matrix(entity.ptr().byte_add(4), entity.matrix().get().into());
        }
        let mut out = [0f32; 3];
        let r = multiply3x3_transposed(GPtr::from_raw(out.as_mut_ptr()).cast(), GPtr::from_raw(v.as_mut_ptr()).cast(),
            entity.matrix().get().into());
        point = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
        let rw = entity.rw_object().read();
        if rw.is_null() {
            return;
        }
        rd::<GPtr<u8>>(rw, 4).byte_add(0x10)
    } else {
        created = GPtr::from_addr(fx_rw_matrix_create(fx) as usize);
        fx_create_mat_from_vec(this, created, origin, target);
        created
    };
    if !parent.is_null() {
        let pp = GPtr::from_raw(point.as_mut_ptr()).cast::<u8>();
        let names: &[u32] = if gunflash as u8 != 0 { &[STR_GUNFLASH.ptr().addr() as u32, GUNSMOKE] } else { &[GUNSMOKE] };
        for &name in names {
            let s = fx_create_system(fx, GPtr::from_addr(name as usize), pp, parent, 0);
            if !s.is_null() {
                if entity.is_null() {
                    fx_system_copy_parent_matrix(s);
                }
                fx_system_play_and_kill(s);
            }
        }
    }
    if !created.is_null() {
        fx_rw_matrix_destroy(fx, created.addr() as u32);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_FX_TRIGGER_GUNSHOT];
