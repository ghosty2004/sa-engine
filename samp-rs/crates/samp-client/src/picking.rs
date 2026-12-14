//! samp's entity ray tests, shared by the DLL (game memory and functions) and the hosted client (the game
//! adapter): the bounding-sphere line test and the object pool's pick (selection mode, the camera target). The
//! game side is [`CollisionWorld`].

use crate::objedit;
use crate::worldents::{REMOVED_BUILDING_MODEL, dist3};

/// What the ray tests need from the game.
pub trait CollisionWorld {
    /// An entity (ped, vehicle or object).
    type Entity: Copy + PartialEq;
    /// Whether the entity has its RenderWare object (it is streamed in).
    fn has_rw(&self, e: Self::Entity) -> bool;
    /// Whether the entity is live in the world (samp: not deleted, in the moving list).
    fn in_world(&self, e: Self::Entity) -> bool;
    /// The entity's position (its matrix's).
    fn position(&self, e: Self::Entity) -> Option<[f32; 3]>;
    /// The bounding sphere (`CEntity::GetBoundCentre`, the collision model's radius); `None` without a collision
    /// model.
    fn bounds(&self, e: Self::Entity) -> Option<([f32; 3], f32)>;
    /// `RwCameraFrustumTestSphere` with the scene's camera.
    fn sphere_visible(&self, centre: [f32; 3], radius: f32) -> bool;
    /// `CCollision::TestLineSphere`.
    fn line_hits_sphere(&self, start: [f32; 3], end: [f32; 3], centre: [f32; 3], radius: f32) -> bool;
    /// `CCollision::SphereCastVsEntity` of spheres of `radius` (with a collision cache of its own); `None` when
    /// the entity does not use collision or has no collision data.
    fn sphere_cast(&self, e: Self::Entity, start: [f32; 3], end: [f32; 3], radius: f32) -> Option<bool>;
    /// `CWorld::ProcessLineOfSight(start, end, ...)` against buildings, and vehicles / peds / objects as asked:
    /// the hit point, or `end` when nothing was hit.
    fn los_end(&self, start: [f32; 3], end: [f32; 3], vehicles: bool, peds: bool, objects: bool) -> [f32; 3];
}

/// samp's bounding-sphere line test (with its frustum check on): the entity's model needs a collision model; the
/// bounding sphere must not be outside the camera frustum; then the segment is tested against a sphere of
/// [`objedit::pick_radius`] × `scale` around the centre. Mirrors samp.dll B 0x100B65E0.
pub fn bound_sphere_hit<W: CollisionWorld + ?Sized>(
    w: &W,
    start: [f32; 3],
    end: [f32; 3],
    e: W::Entity,
    scale: f32,
) -> bool {
    let Some((c, r)) = w.bounds(e) else { return false };
    w.sphere_visible(c, r) && w.line_hits_sphere(start, end, c, objedit::pick_radius(r) * scale)
}

/// The object pool ray test, used by selection mode (`max` 150) and the camera target (`max` 40): of the created
/// objects other than model 19300 that are closer to `start` than the best so far (initially `max`), the ones the
/// segment hits — a sphere cast (radius 0.25 spheres) against the collision model when the entity uses collision
/// and has collision data, else [`bound_sphere_hit`] — and the nearest of those wins. `list` holds (id, entity,
/// model). Mirrors samp.dll B 0x10012E40.
pub fn pick_within<W: CollisionWorld + ?Sized>(
    w: &W,
    start: [f32; 3],
    end: [f32; 3],
    list: &[(u16, W::Entity, i32)],
    max: f32,
) -> Option<(u16, W::Entity, i32)> {
    let mut best_d = max;
    let mut best = None;
    for &(id, e, model) in list {
        if !w.has_rw(e) || model == REMOVED_BUILDING_MODEL {
            continue;
        }
        let Some(p) = w.position(e) else { continue };
        let d = dist3(p, start);
        if d >= best_d || w.bounds(e).is_none() {
            continue;
        }
        let hit = match w.sphere_cast(e, start, end, objedit::PICK_SPHERE_RADIUS) {
            Some(h) => h,
            None => bound_sphere_hit(w, start, end, e, 1.0),
        };
        if hit {
            best_d = d;
            best = Some((id, e, model));
        }
    }
    best
}
