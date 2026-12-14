//! The line and sphere test host functions (API 1.23): the world's line of sight, an entity's bounding sphere and
//! a sphere cast against its collision model, a line against a sphere, a sphere against the camera's frustum, and
//! the camera's source; with 1.24 an entity's physical flags, the pause map's target blip and background, and the
//! waypoint.

use sa_access::{LineFlags, line_hits_sphere, sphere_visible};
use sa_mod_api::{Call, attach, collision, status};
use sa_types::{EntityRef, ObjectRef, PedRef, Vec3, VehicleRef};

use crate::api::{CallCtx, Mem};
use crate::objects::floats;

/// Entity `handle` of [`attach`] kind `kind`.
fn entity(kind: i32, handle: i32) -> Option<EntityRef> {
    let h = handle as u32;
    match kind {
        attach::PED => Some(EntityRef::Ped(PedRef(h))),
        attach::VEHICLE => Some(EntityRef::Vehicle(VehicleRef(h))),
        attach::OBJECT => Some(EntityRef::Object(ObjectRef(h))),
        _ => None,
    }
}

/// The kind and handle of a hit's entity in `line_of_sight`'s record.
fn hit_entity(e: Option<EntityRef>) -> (i32, i32) {
    match e {
        Some(EntityRef::Ped(p)) => (attach::PED, p.0 as i32),
        Some(EntityRef::Vehicle(v)) => (attach::VEHICLE, v.0 as i32),
        Some(EntityRef::Object(o)) => (attach::OBJECT, o.0 as i32),
        Some(EntityRef::Building(a)) => (collision::BUILDING, a as i32),
        Some(EntityRef::Dummy(a)) => (collision::DUMMY, a as i32),
        _ => (collision::NONE, 0),
    }
}

/// The two ends of the line at `ptr`.
fn line(mem: &dyn Mem, ptr: i32) -> Option<(Vec3, Vec3)> {
    let w = floats::<6>(mem, ptr)?;
    Some((Vec3::new(w[0], w[1], w[2]), Vec3::new(w[3], w[4], w[5])))
}

pub(crate) fn write_words(mem: &mut dyn Mem, ptr: i32, words: &[u32]) -> bool {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    u32::try_from(ptr).is_ok_and(|p| mem.write(p, &bytes))
}

/// The calls of this module: `None` for any other call.
pub fn calls(ctx: &mut CallCtx, mem: &mut dyn Mem, call: Call) -> Option<i32> {
    if !matches!(
        call,
        Call::line_of_sight { .. }
            | Call::entity_bounds { .. }
            | Call::sphere_cast_entity { .. }
            | Call::line_hits_sphere { .. }
            | Call::sphere_visible { .. }
            | Call::camera_source { .. }
            | Call::entity_physical_flags { .. }
            | Call::menu_target_blip {}
            | Call::menu_background_sprite {}
            | Call::waypoint { .. }
    ) {
        return None;
    }
    let Some(game) = ctx.game.clone() else {
        return Some(status::NOT_FOUND);
    };
    let g = game.0.borrow();
    Some(match call {
        Call::line_of_sight {
            line_ptr,
            flags,
            out_ptr,
        } => {
            let Some((from, to)) = line(mem, line_ptr) else {
                return Some(status::BAD_ARG);
            };
            let bit = |b: i32| flags & b != 0;
            let f = LineFlags {
                buildings: bit(collision::BUILDINGS),
                vehicles: bit(collision::VEHICLES),
                peds: bit(collision::PEDS),
                objects: bit(collision::OBJECTS),
                dummies: bit(collision::DUMMIES),
                see_through: bit(collision::SEE_THROUGH),
                ignore_camera_entity: bit(collision::IGNORE_CAMERA_ENTITY),
            };
            match g.line_of_sight(from, to, f) {
                None => 0,
                Some(h) => {
                    let (kind, handle) = hit_entity(h.entity);
                    let (p, n) = (h.point, h.normal);
                    let words = [p.x, p.y, p.z, n.x, n.y, n.z]
                        .map(f32::to_bits)
                        .into_iter()
                        .chain([kind as u32, handle as u32]);
                    let words: Vec<u32> = words.collect();
                    debug_assert_eq!(words.len(), collision::HIT_WORDS);
                    if !write_words(mem, out_ptr, &words) {
                        return Some(status::BAD_ARG);
                    }
                    1
                }
            }
        }
        Call::entity_bounds {
            kind,
            handle,
            out_ptr,
        } => {
            let Some(e) = entity(kind, handle) else {
                return Some(status::BAD_ARG);
            };
            match g.entity_bounds(e) {
                Err(_) => status::NOT_FOUND,
                Ok(None) => status::FAILED,
                Ok(Some((c, r))) => {
                    if !write_words(mem, out_ptr, &[c.x, c.y, c.z, r].map(f32::to_bits)) {
                        return Some(status::BAD_ARG);
                    }
                    status::OK
                }
            }
        }
        Call::sphere_cast_entity {
            kind,
            handle,
            line_ptr,
            radius,
        } => {
            let Some(e) = entity(kind, handle) else {
                return Some(status::BAD_ARG);
            };
            let Some((from, to)) = line(mem, line_ptr).filter(|_| radius.is_finite()) else {
                return Some(status::BAD_ARG);
            };
            match g.sphere_cast_entity(e, from, to, radius) {
                Err(_) => status::NOT_FOUND,
                Ok(None) => status::FAILED,
                Ok(Some(hit)) => i32::from(hit),
            }
        }
        Call::line_hits_sphere { line_ptr, sphere_ptr } => {
            let (Some((from, to)), Some(s)) = (line(mem, line_ptr), floats::<4>(mem, sphere_ptr)) else {
                return Some(status::BAD_ARG);
            };
            i32::from(line_hits_sphere(from, to, Vec3::new(s[0], s[1], s[2]), s[3]))
        }
        Call::sphere_visible { x, y, z, radius } => {
            if ![x, y, z, radius].iter().all(|v| v.is_finite()) {
                return Some(status::BAD_ARG);
            }
            i32::from(sphere_visible(Vec3::new(x, y, z), radius))
        }
        Call::camera_source { out_ptr } => {
            let c = g.camera().source;
            if !write_words(mem, out_ptr, &[c.x, c.y, c.z].map(f32::to_bits)) {
                return Some(status::BAD_ARG);
            }
            status::OK
        }
        Call::entity_physical_flags { kind, handle, out_ptr } => {
            let Some(e) = entity(kind, handle) else { return Some(status::BAD_ARG) };
            match g.physical_flags(e) {
                Err(_) => status::NOT_FOUND,
                Ok(f) if write_words(mem, out_ptr, &[f]) => status::OK,
                Ok(_) => status::BAD_ARG,
            }
        }
        Call::menu_target_blip {} => g.menu_target_blip(),
        Call::menu_background_sprite {} => i32::from(g.menu_background_sprite()),
        Call::waypoint { out_ptr } => match g.waypoint() {
            None => 0,
            Some((x, y)) if write_words(mem, out_ptr, &[x.to_bits(), y.to_bits()]) => 1,
            Some(_) => status::BAD_ARG,
        },
        _ => return None,
    })
}
