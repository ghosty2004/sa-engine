//! The object pool ray test used for picking (selection mode and the camera target).

use super::*;
use crate::picking::{self, CollisionWorld};

/// `CCollision::SphereCastVsEntity` (cdecl), `CCollision::TestLineSphere` (cdecl), `CEntity::GetBoundCentre`
/// (thiscall) and `gpColCache`, used by the pick ray test.
const SPHERE_CAST_VS_ENTITY: u32 = 0x419F00;
const TEST_LINE_SPHERE: u32 = 0x417470;
const GET_BOUND_CENTRE: u32 = 0x534250;
const COL_CACHE_PTR: u32 = 0x9655CC;

/// Our copy of samp's own collision cache for the pick (zero-initialised, like samp's .bss buffer); swapped into
/// `gpColCache` around the sphere cast.
static mut PICK_COL_CACHE: [u32; 0x420] = [0; 0x420];

/// `CWorld::ProcessLineOfSight` (cdecl).
const PROCESS_LINE_OF_SIGHT: u32 = 0x56BA00;

/// The game side of samp's ray tests on the original executable: entities by address.
pub struct DllWorld;

impl CollisionWorld for DllWorld {
    type Entity = u32;

    fn has_rw(&self, e: u32) -> bool {
        rd::<u32>(e + 0x18) != 0
    }

    fn in_world(&self, e: u32) -> bool {
        crate::client::ped_in_world(e)
    }

    fn position(&self, e: u32) -> Option<[f32; 3]> {
        rows(e).map(|(_, p)| p)
    }

    fn bounds(&self, e: u32) -> Option<([f32; 3], f32)> {
        let model = i32::from(rd::<i16>(e + 0x22));
        let mi = wh::model_info(model);
        let col: u32 = if mi != 0 { rd(mi + g::MI_COL_MODEL) } else { 0 };
        if col == 0 {
            return None;
        }
        let mut c = [0.0f32; 3];
        // SAFETY: CEntity::GetBoundCentre(CVector&) on a live entity.
        unsafe {
            let f: extern "thiscall" fn(u32, *mut [f32; 3]) = std::mem::transmute(GET_BOUND_CENTRE as usize);
            f(e, &mut c);
        }
        Some((c, rd(col + 0x24)))
    }

    fn sphere_visible(&self, centre: [f32; 3], radius: f32) -> bool {
        let sphere: [f32; 4] = [centre[0], centre[1], centre[2], radius];
        let cam: u32 = rd(g::SCENE_CAMERA);
        // SAFETY: RwCameraFrustumTestSphere(camera, RwSphere*) (cdecl).
        cam != 0
            && unsafe {
                let f: extern "C" fn(u32, *const [f32; 4]) -> i32 =
                    std::mem::transmute(g::RW_CAMERA_FRUSTUM_TEST_SPHERE as usize);
                f(cam, &sphere) != 0
            }
    }

    fn line_hits_sphere(&self, start: [f32; 3], end: [f32; 3], c: [f32; 3], radius: f32) -> bool {
        let line: [f32; 8] =
            [start[0] - c[0], start[1] - c[1], start[2] - c[2], 0.0, end[0] - c[0], end[1] - c[1], end[2] - c[2], 0.0];
        let sph: [f32; 5] = [0.0, 0.0, 0.0, radius, 0.0];
        // SAFETY: CCollision::TestLineSphere(const CColLine&, const CColSphere&) (cdecl).
        unsafe {
            let f: extern "C" fn(*const [f32; 8], *const [f32; 5]) -> u8 =
                std::mem::transmute(TEST_LINE_SPHERE as usize);
            f(&line, &sph) & 1 != 0
        }
    }

    fn sphere_cast(&self, e: u32, start: [f32; 3], end: [f32; 3], r: f32) -> Option<bool> {
        let model = i32::from(rd::<i16>(e + 0x22));
        let mi = wh::model_info(model);
        let col: u32 = if mi != 0 { rd(mi + g::MI_COL_MODEL) } else { 0 };
        let uses_collision = rd::<u8>(e + g::ENTITY_FLAGS) & 1 != 0;
        if col == 0 || !uses_collision || rd::<u32>(col + 0x2C) == 0 {
            return None;
        }
        let a: [f32; 5] = [start[0], start[1], start[2], r, 0.0];
        let b: [f32; 5] = [end[0], end[1], end[2], r, 0.0];
        // SAFETY: GTA's cdecl sphere cast on a live object; gpColCache points at our buffer during the call.
        unsafe {
            let old: u32 = rd(COL_CACHE_PTR);
            wr(COL_CACHE_PTR, std::ptr::addr_of_mut!(PICK_COL_CACHE) as u32);
            let f: extern "C" fn(*const [f32; 5], *const [f32; 5], u32) -> u8 =
                std::mem::transmute(SPHERE_CAST_VS_ENTITY as usize);
            let h = f(&a, &b, e) & 1 != 0;
            wr(COL_CACHE_PTR, old);
            Some(h)
        }
    }

    fn los_end(&self, start: [f32; 3], end: [f32; 3], vehicles: bool, peds: bool, objects: bool) -> [f32; 3] {
        type Los = extern "C" fn(*const f32, *const f32, *mut f32, *mut u32, u8, u8, u8, u8, u8, u8, u8, u8) -> u8;
        let mut colpoint = [0f32; 16];
        let mut entity = 0u32;
        let (v, p, o) = (u8::from(vehicles), u8::from(peds), u8::from(objects));
        // SAFETY: GTA's cdecl line-of-sight query with valid in/out buffers, main thread.
        unsafe {
            let f: Los = std::mem::transmute(PROCESS_LINE_OF_SIGHT as usize);
            f(start.as_ptr(), end.as_ptr(), colpoint.as_mut_ptr(), &mut entity, 1, v, p, o, 0, 0, 0, 0);
        }
        if entity != 0 { [colpoint[0], colpoint[1], colpoint[2]] } else { end }
    }
}

/// [`picking::pick_within`] with selection mode's 150 m.
pub fn pick(start: [f32; 3], end: [f32; 3], list: &[(u16, u32, i32)]) -> Option<(u16, u32, i32)> {
    picking::pick_within(&DllWorld, start, end, list, objedit::PICK_DISTANCE)
}
