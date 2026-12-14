//! The camera target on the hosted client: RPC 170 turns it on, then RPC 168 reports the object, vehicle, player
//! and actor under the camera ray whenever that set changes ([`crate::camtarget`]), with samp's ray tests
//! ([`crate::picking`]) on the game adapter.

use sa_samp_api::world::LineFilter;
use sa_samp_api::{EntityRef, GameAdapter, Vec3};
use samp_proto::raknet::Reliability;
use samp_proto::rpcs::session::OnPlayerCameraTarget;

use super::HostedClient;
use crate::camtarget::{self, Candidates};
use crate::picking::CollisionWorld;

fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn v3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

/// The game side of samp's ray tests on the game adapter.
pub(super) struct AdapterWorld<'a>(pub &'a dyn GameAdapter);

impl CollisionWorld for AdapterWorld<'_> {
    type Entity = EntityRef;

    fn has_rw(&self, e: EntityRef) -> bool {
        match e {
            EntityRef::Object(o) => self.0.object_has_rw(o).unwrap_or(false),
            _ => true,
        }
    }

    fn in_world(&self, e: EntityRef) -> bool {
        match e {
            EntityRef::Ped(p) => self.0.ped_in_world(p),
            _ => self.position(e).is_some(),
        }
    }

    fn position(&self, e: EntityRef) -> Option<[f32; 3]> {
        let m = match e {
            EntityRef::Ped(p) => self.0.ped_snapshot(p).ok()?.matrix,
            EntityRef::Vehicle(v) => self.0.vehicle_snapshot(v).ok()?.matrix,
            EntityRef::Object(o) => self.0.object_matrix(o).ok()?,
            _ => return None,
        };
        Some(arr(m.pos))
    }

    fn bounds(&self, e: EntityRef) -> Option<([f32; 3], f32)> {
        self.0.entity_bounds(e).ok().flatten().map(|(c, r)| (arr(c), r))
    }

    fn sphere_visible(&self, centre: [f32; 3], radius: f32) -> bool {
        self.0.sphere_visible(v3(centre), radius)
    }

    fn line_hits_sphere(&self, start: [f32; 3], end: [f32; 3], centre: [f32; 3], radius: f32) -> bool {
        self.0.line_hits_sphere(v3(start), v3(end), v3(centre), radius)
    }

    fn sphere_cast(&self, e: EntityRef, start: [f32; 3], end: [f32; 3], radius: f32) -> Option<bool> {
        self.0.sphere_cast_entity(e, v3(start), v3(end), radius).ok().flatten()
    }

    fn los_end(&self, start: [f32; 3], end: [f32; 3], vehicles: bool, peds: bool, objects: bool) -> [f32; 3] {
        let filter = LineFilter { buildings: true, vehicles, peds, objects, ..LineFilter::default() };
        self.0.line_of_sight(v3(start), v3(end), filter).map_or(end, |h| arr(h.point))
    }
}

impl HostedClient {
    /// RPC 170.
    pub(super) fn set_camera_targeting(&mut self, on: bool) {
        self.behaviour.cam_target.enabled = on;
        self.note(format!("SetPlayerCameraTargeting {on}"));
    }

    /// RPC 168 sender, once per sync tick ([`camtarget::CamTarget::tick`]).
    pub(super) fn camera_target_tick(&mut self, game: &dyn GameAdapter) {
        let now_ms = self.start.elapsed().as_millis() as u32;
        let send = if self.behaviour.cam_target.enabled {
            let objects = self.objects.pick_list();
            let pooled = |l: Vec<(u16, EntityRef)>| {
                let mut l = l;
                l.sort_by_key(|x| x.0);
                l
            };
            let vehicles = pooled(self.vehicles.iter().map(|(&id, &v)| (id, EntityRef::Vehicle(v))).collect());
            let players = pooled(self.players.iter().map(|(&id, &p)| (id, EntityRef::Ped(p))).collect());
            let actors: Vec<(u16, EntityRef)> =
                self.world.actors.iter().map(|(&id, a)| (id, EntityRef::Ped(a.ped))).collect();
            let own_vehicle = game
                .local_player()
                .and_then(|me| game.ped_snapshot(me).ok())
                .and_then(|s| s.vehicle)
                .map(EntityRef::Vehicle);
            let cam = game.camera();
            let c =
                Candidates { objects: &objects, vehicles: &vehicles, players: &players, actors: &actors, own_vehicle };
            let w = AdapterWorld(game);
            let (front, source, pos) = (arr(cam.front), arr(cam.source), arr(cam.matrix.pos));
            self.behaviour.cam_target.tick(now_ms, || camtarget::targets(&w, front, source, pos, &c))
        } else {
            self.behaviour.cam_target.tick(now_ms, || [camtarget::NONE; 4])
        };
        if let Some([object_id, vehicle_id, player_id, actor_id]) = send {
            self.note(format!("RPC 168 object {object_id} vehicle {vehicle_id} player {player_id} actor {actor_id}"));
            self.net.send_rpc(
                &OnPlayerCameraTarget { object_id, vehicle_id, player_id, actor_id },
                Reliability::ReliableOrdered,
            );
        }
    }
}
