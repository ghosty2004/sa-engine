//! Line and sphere tests against the world and single entities, through the game's own collision functions:
//! `CWorld::ProcessLineOfSight`, `CCollision::TestLineSphere`, `CCollision::SphereCastVsEntity` and
//! `RwCameraFrustumTestSphere` with the scene's camera.

use sa_core::bindings::{
    camera_frustum_test_sphere, process_line_of_sight, sphere_cast_vs_entity, test_line_sphere,
};
use sa_core::mem::GPtr;
use sa_types::{EntityRef, GameResult, ModelId, Vec3};

use crate::addr::off;
use crate::objects::{ENTITY_FLAGS, FLAG_USES_COLLISION};
use crate::{Game, View};

/// `CEntity::m_nType` (+0x36, low three bits): 1 building, 5 dummy.
const ENTITY_TYPE: u32 = 0x36;
const TYPE_BUILDING: u8 = 1;
const TYPE_DUMMY: u8 = 5;
/// `CBaseModelInfo::m_pColModel`; `CColModel`'s bounding sphere (centre +0x18, radius +0x24) and
/// `m_pColData` (+0x2C).
const MI_COL_MODEL: u32 = 0x14;
const COL_SPHERE_CENTRE: u32 = 0x18;
const COL_SPHERE_RADIUS: u32 = 0x24;
const COL_DATA: u32 = 0x2C;
/// `CColPoint`: the point, then the normal at +0x10 (0x2C bytes).
const COL_POINT_WORDS: usize = 0x2C / 4;
const COL_POINT_NORMAL: usize = 4;
/// `Scene.m_pRwCamera`.
const SCENE_CAMERA: u32 = 0xC1703C;
/// `CCollision::ms_colCache` entries pointer, which `SphereCastVsEntity` appends to.
const COL_CACHE: usize = 0x9655CC;
/// Entries of a collision cache (16 bytes each, as many as the game's own).
const COL_CACHE_WORDS: usize = 0x420;

/// Which entities a line test considers (the flags of `CWorld::ProcessLineOfSight`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineFlags {
    /// Buildings.
    pub buildings: bool,
    /// Vehicles.
    pub vehicles: bool,
    /// Peds.
    pub peds: bool,
    /// Objects.
    pub objects: bool,
    /// Dummies.
    pub dummies: bool,
    /// See-through surfaces count as hits.
    pub see_through: bool,
    /// The camera's ignored entity is skipped.
    pub ignore_camera_entity: bool,
}

/// The first thing a line test hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldHit {
    /// Where.
    pub point: Vec3,
    /// The surface normal there.
    pub normal: Vec3,
    /// The entity: a pooled ped, vehicle or object by handle, a building or dummy by address.
    pub entity: Option<EntityRef>,
}

impl<V: View> Game<V> {
    /// `CWorld::ProcessLineOfSight(from, to, ...)` with `flags` (not shooting through): the nearest hit.
    pub fn line_of_sight(&self, from: Vec3, to: Vec3, flags: LineFlags) -> Option<WorldHit> {
        let mut a = [from.x, from.y, from.z];
        let mut b = [to.x, to.y, to.z];
        let mut cp = [0f32; COL_POINT_WORDS];
        let mut entity = 0u32;
        let f = flags;
        let hit = process_line_of_sight(
            GPtr::from_raw(a.as_mut_ptr().cast()),
            GPtr::from_raw(b.as_mut_ptr().cast()),
            GPtr::from_raw(cp.as_mut_ptr().cast()),
            GPtr::from_raw((&mut entity as *mut u32).cast()),
            u8::from(f.buildings),
            u8::from(f.vehicles),
            u8::from(f.peds),
            u8::from(f.objects),
            u8::from(f.dummies),
            u8::from(f.see_through),
            u8::from(f.ignore_camera_entity),
            0,
        );
        (hit != 0).then(|| WorldHit {
            point: Vec3::new(cp[0], cp[1], cp[2]),
            normal: Vec3::new(
                cp[COL_POINT_NORMAL],
                cp[COL_POINT_NORMAL + 1],
                cp[COL_POINT_NORMAL + 2],
            ),
            entity: self.hit_entity(entity),
        })
    }

    fn hit_entity(&self, address: u32) -> Option<EntityRef> {
        if address == 0 {
            return None;
        }
        self.entity_at(address)
            .or_else(|| match self.view.read_u8(address + ENTITY_TYPE) & 7 {
                TYPE_BUILDING => Some(EntityRef::Building(address)),
                TYPE_DUMMY => Some(EntityRef::Dummy(address)),
                _ => None,
            })
    }

    /// The collision model of the entity at `p`, 0 for none.
    fn col_model_at(&self, p: u32) -> u32 {
        let model = ModelId(i32::from(self.view.read_i16(p + off::MODEL)));
        self.model_info(model)
            .map_or(0, |mi| self.view.read_u32(mi + MI_COL_MODEL))
    }

    /// The bounding sphere of the entity at `p` (`CEntity::GetBoundCentre`: the collision model's sphere centre
    /// through the entity's matrix, and its radius), `None` without a collision model.
    pub(crate) fn bounds_at(&self, p: u32) -> Option<(Vec3, f32)> {
        let col = self.col_model_at(p);
        (col != 0).then(|| {
            let m = self.entity_matrix(p);
            (
                transform(&m, self.view.read_vec3(col + COL_SPHERE_CENTRE)),
                self.view.read_f32(col + COL_SPHERE_RADIUS),
            )
        })
    }

    /// `CPhysical::m_nPhysicalFlags` of ped, vehicle or object `e`.
    pub fn physical_flags(&self, e: EntityRef) -> GameResult<u32> {
        Ok(self.view.read_u32(self.entity_addr(e)? + off::PHYSICAL_FLAGS))
    }

    /// The bounding sphere of ped, vehicle or object `e` ([`Game::bounds_at`]); `Ok(None)` without a collision
    /// model.
    pub fn entity_bounds(&self, e: EntityRef) -> GameResult<Option<(Vec3, f32)>> {
        Ok(self.bounds_at(self.entity_addr(e)?))
    }

    /// `CCollision::SphereCastVsEntity` of a sphere of `radius` swept from `from` to `to` against `e`'s collision
    /// model, into a cache of its own (swapped into `ms_colCache` for the call, so the game's entries stay).
    /// `Ok(None)` when the entity does not use collision or its model has no collision data.
    pub fn sphere_cast_entity(
        &self,
        e: EntityRef,
        from: Vec3,
        to: Vec3,
        radius: f32,
    ) -> GameResult<Option<bool>> {
        let p = self.entity_addr(e)?;
        let col = self.col_model_at(p);
        let uses_collision = self.view.read_u32(p + ENTITY_FLAGS) & FLAG_USES_COLLISION != 0;
        if col == 0 || !uses_collision || self.view.read_u32(col + COL_DATA) == 0 {
            return Ok(None);
        }
        let mut a = [from.x, from.y, from.z, radius, 0.0];
        let mut b = [to.x, to.y, to.z, radius, 0.0];
        let mut cache = vec![0u32; COL_CACHE_WORDS];
        let slot = GPtr::<GPtr<u8>>::from_addr(COL_CACHE);
        let old = slot.read();
        slot.write(GPtr::from_raw(cache.as_mut_ptr().cast()));
        let hit = sphere_cast_vs_entity(
            GPtr::from_raw(a.as_mut_ptr().cast()),
            GPtr::from_raw(b.as_mut_ptr().cast()),
            GPtr::from_addr(p as usize),
        );
        slot.write(old);
        Ok(Some(hit & 1 != 0))
    }
}

/// `CCollision::TestLineSphere`: whether the segment `from`..`to` touches the sphere.
pub fn line_hits_sphere(from: Vec3, to: Vec3, centre: Vec3, radius: f32) -> bool {
    let mut line = [from.x, from.y, from.z, 0.0, to.x, to.y, to.z, 0.0];
    let mut sphere = [centre.x, centre.y, centre.z, radius, 0.0];
    test_line_sphere(
        GPtr::from_raw(line.as_mut_ptr()),
        GPtr::from_raw(sphere.as_mut_ptr()),
    ) & 1
        != 0
}

/// `RwCameraFrustumTestSphere` with the scene's camera: whether the sphere is not wholly outside its frustum
/// (false without a camera).
pub fn sphere_visible(centre: Vec3, radius: f32) -> bool {
    let cam = GPtr::<GPtr<u8>>::from_addr(SCENE_CAMERA as usize).read();
    if cam.is_null() {
        return false;
    }
    let mut sphere = [centre.x, centre.y, centre.z, radius];
    camera_frustum_test_sphere(cam, GPtr::from_raw(sphere.as_mut_ptr().cast())) != 0
}

/// `p` transformed by `m`.
fn transform(m: &sa_types::Matrix, p: Vec3) -> Vec3 {
    let c = |i: fn(Vec3) -> f32| i(m.right) * p.x + i(m.forward) * p.y + i(m.up) * p.z + i(m.pos);
    Vec3::new(c(|v| v.x), c(|v| v.y), c(|v| v.z))
}
