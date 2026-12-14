//! The local player's world bounds, drunk handling, spectating and camera attachment on the hosted client, with
//! samp-rs's shared rules (`crate::behaviour`) applied through the adapter (the DLL client's side is
//! `behaviourclient`).

use samp_proto::time::Instant;

use sa_samp_api::camera::CameraCut;
use sa_samp_api::{GameAdapter, Matrix, PedRef, Vec3, VehicleRef};
use samp_proto::sync::player::SpectatorSync;

use super::{HostedClient, report};
use crate::behaviour::{self as bh, Bounds, Drunk, SpecTarget, Spectate};
use crate::footsync::{self, pedstate};

/// What the hosted client keeps of RPCs 17, 35, 81, 124 / 126 / 127 and 170.
#[derive(Debug, Default)]
pub(super) struct HostedBehaviour {
    bounds: Bounds,
    drunk: Drunk,
    spectate: Spectate,
    last_212: Option<Instant>,
    /// The object id of RPC 81 the camera follows.
    attached: Option<u16>,
    /// RPC 170's flag and RPC 168's last report.
    pub(super) cam_target: crate::camtarget::CamTarget,
}

fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn v3(a: [f32; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

impl HostedClient {
    /// The drunk level the 205 stats packet carries.
    pub(super) fn drunk_level(&self) -> i32 {
        self.behaviour.drunk.level
    }

    /// Whether spectator mode is on (RPC 124).
    pub(super) fn spectating(&self) -> bool {
        self.behaviour.spectate.on
    }

    /// RPC 17.
    pub(super) fn set_world_bounds(&mut self, b: Bounds) {
        self.behaviour.bounds = b;
        self.note(format!("SetWorldBounds x {}..{} y {}..{}", b.min_x, b.max_x, b.min_y, b.max_y));
    }

    /// RPC 35.
    pub(super) fn set_drunk_level(&mut self, level: i32) {
        self.behaviour.drunk.level = level;
        self.note(format!("SetPlayerDrunkLevel {level}"));
    }

    /// The world bounds on the spawned frame, outside interiors: on foot the player, driving a server vehicle that
    /// vehicle, is pushed back inside ([`bh::push_back`]); on foot the player is disarmed. Then samp's message.
    /// Mirrors samp.dll B 0x10003F40 / 0x10003FB0.
    pub(super) fn bounds_tick(&mut self, game: &mut dyn GameAdapter, me: PedRef, s: &sa_samp_api::peds::PedSnapshot) {
        let b = self.behaviour.bounds;
        let pushed = match (s.ped_state, s.vehicle) {
            (pedstate::DRIVING, Some(v)) => {
                if game.area_raw() & 0xFF != 0 || !self.vehicles.values().any(|x| *x == v) {
                    return;
                }
                self.push_back_vehicle(game, v, &b)
            }
            (_, None) => {
                if game.area_raw() & 0xFF != 0 {
                    return;
                }
                let Some(p) = bh::push_back(arr(s.matrix.pos), arr(s.move_speed), &b) else { return };
                report(self, "set_ped_move_speed", game.set_ped_move_speed(me, v3(p.speed)));
                let m = Matrix { pos: Vec3::new(s.matrix.pos.x, s.matrix.pos.y, p.z), ..s.matrix };
                report(self, "set_ped_matrix", game.set_ped_matrix(me, &m));
                report(self, "set_current_weapon", game.set_current_weapon(me, sa_samp_api::WeaponType(0)));
                true
            }
            (_, Some(_)) => false,
        };
        if pushed {
            report(self, "clear_prints", game.clear_prints());
            report(self, "big_message", game.big_message(bh::BOUNDS_TEXT, bh::BOUNDS_TEXT_MS, bh::BOUNDS_TEXT_STYLE as u16));
        }
    }

    fn push_back_vehicle(&mut self, game: &mut dyn GameAdapter, v: VehicleRef, b: &Bounds) -> bool {
        let Ok(s) = game.vehicle_snapshot(v) else { return false };
        let Some(p) = bh::push_back(arr(s.matrix.pos), arr(s.move_speed), b) else { return false };
        report(self, "set_vehicle_speed", game.set_vehicle_speed(v, v3(p.speed), s.turn_speed));
        let m = Matrix { pos: Vec3::new(s.matrix.pos.x, s.matrix.pos.y, p.z), ..s.matrix };
        report(self, "set_vehicle_matrix", game.set_vehicle_matrix(v, &m));
        true
    }

    /// One drunk frame of the spawned player ([`Drunk::tick`]).
    pub(super) fn drunk_tick(&mut self, game: &mut dyn GameAdapter, s: &sa_samp_api::peds::PedSnapshot) {
        let driving = s.vehicle.filter(|_| s.ped_state == pedstate::DRIVING);
        let vehicle = driving.and_then(|v| game.vehicle_snapshot(v).ok().map(|vs| (v, vs)));
        let now_ms = self.start.elapsed().as_millis() as u32;
        let step = self.behaviour.drunk.tick(now_ms.max(1), vehicle.as_ref().map(|(_, vs)| arr(vs.move_speed)));
        self.apply_drunk(game, step, vehicle.map(|(v, vs)| (v, vs.move_speed, vs.turn_speed)));
    }

    /// Not spawned ([`Drunk::not_spawned`]).
    pub(super) fn drunk_not_spawned(&mut self, game: &mut dyn GameAdapter) {
        if let Some(step) = self.behaviour.drunk.not_spawned() {
            self.apply_drunk(game, step, None);
        }
    }

    fn apply_drunk(&mut self, game: &mut dyn GameAdapter, step: bh::DrunkStep, v: Option<(VehicleRef, Vec3, Vec3)>) {
        report(self, "set_drunkenness", game.set_drunkenness(step.drunkenness));
        if let (Some(w), Some((v, mv, t))) = (step.wobble, v) {
            report(self, "set_vehicle_speed", game.set_vehicle_speed(v, mv, Vec3::new(t.x, t.y, t.z + w)));
        }
    }

    /// RPC 124. Off with the class-selection flag set enters class selection; else leaving spectator mode while
    /// spectating runs the spawn.
    pub(super) fn toggle_spectating(&mut self, enable: bool, game: &mut dyn GameAdapter) {
        let spawn = self.behaviour.spectate.toggle(enable);
        self.note(format!("TogglePlayerSpectating {enable}"));
        if !enable && self.take_class_selection_flag() {
            self.note("spectating off with the class-selection flag -> class selection".into());
            self.spawned = false;
            let count = self.class_sel.count();
            self.enter_class_selection(game, count);
        } else if spawn {
            self.spawn_local(game);
        }
    }

    /// RPC 126.
    pub(super) fn spectate_player(&mut self, id: u16, mode: u8) {
        let ok = self.other_spectatable(id);
        self.behaviour.spectate.player(id, mode, |_| ok);
        self.note(format!("PlayerSpectatePlayer {id} mode {mode} -> {:?}", self.behaviour.spectate.target));
    }

    /// RPC 127.
    pub(super) fn spectate_vehicle(&mut self, id: u16, mode: u8) {
        let exists = self.vehicles.contains_key(&id);
        self.behaviour.spectate.vehicle(id, mode, |_| exists);
        self.note(format!("PlayerSpectateVehicle {id} mode {mode} -> {:?}", self.behaviour.spectate.target));
    }

    /// One spectator tick: a 212 at the on-foot interval, HUD off, the player parked 20 m above the camera with 100
    /// health, then the view (once per target). Mirrors samp.dll B 0x10006530.
    pub(super) fn spectator_tick(&mut self, game: &mut dyn GameAdapter, now: Instant) {
        let Some(me) = game.local_player() else { return };
        let cam = game.camera().matrix.pos;
        let interval = footsync::on_foot_interval(self.on_foot_rate, self.players.len() as u32);
        if self.behaviour.last_212.is_none_or(|t| now.duration_since(t) > interval) {
            self.behaviour.last_212 = Some(now);
            if let Ok(s) = game.ped_snapshot(me) {
                let pad = Self::local_pad(game);
                let keys = footsync::key_word(&pad, Self::key_context(game, me, &s, &pad));
                self.net.send_sync(&SpectatorSync {
                    left_right: pad.left_stick_x,
                    up_down: pad.left_stick_y,
                    keys,
                    position: samp_proto::types::Vec3 { x: cam.x, y: cam.y, z: cam.z },
                });
            }
        }
        report(self, "set_hud_visible", game.set_hud_visible(false));
        report(self, "set_ped_health", game.set_ped_health(me, bh::SPEC_PED_HEALTH));
        report(self, "set_ped_position", game.set_ped_position(me, Vec3::new(cam.x, cam.y, cam.z + bh::SPEC_PED_ABOVE)));
        if let SpecTarget::Player(id) = self.behaviour.spectate.target
            && !(self.players.contains_key(&id) && self.other_spectatable(id))
        {
            self.note(format!("spectated player {id} gone (not streamed in, state 0 or wasted)"));
            self.behaviour.spectate.target = SpecTarget::None;
            self.behaviour.spectate.applied = false;
        }
        if self.behaviour.spectate.applied {
            return;
        }
        let mode = i32::from(self.behaviour.spectate.mode);
        match self.behaviour.spectate.target {
            SpecTarget::None => {
                if game.ped_snapshot(me).is_ok_and(|s| s.vehicle.is_some()) {
                    report(self, "warp_out_of_vehicle", game.warp_out_of_vehicle(me, v3(bh::SPEC_WARP_OUT)));
                }
                self.behaviour.attached = None;
                report(self, "fixed_position", crate::camops::fixed_position(game, v3(bh::SPEC_NO_TARGET_POS)));
                report(self, "look_at", crate::camops::look_at(game, v3(bh::SPEC_NO_TARGET_LOOK), CameraCut::Cut));
                self.behaviour.spectate.applied = true;
            }
            SpecTarget::Player(id) => {
                let Some(&ped) = self.players.get(&id) else { return };
                report(self, "point_at_ped", game.point_at_ped(ped, mode, CameraCut::Cut));
                self.behaviour.spectate.applied = true;
                self.note(format!("spectating player {id} (mode {mode})"));
            }
            SpecTarget::Vehicle(id) => {
                let Some(&v) = self.vehicles.get(&id) else { return };
                report(self, "point_at_vehicle", game.point_at_vehicle(v, mode, CameraCut::Cut));
                self.behaviour.spectate.applied = true;
                self.note(format!("spectating vehicle {id} (mode {mode})"));
            }
        }
    }

    /// ClientCheck (RPC 103) within samp's limits: type 0x48 answers the clock (`bh::client_check_time_arg`); the
    /// memory and model checksums (2, 5, 0x45, 0x46, 0x47) read the client's process memory, which a mod does not
    /// see, and get no reply (as samp gives none for memory it cannot read).
    pub(super) fn client_check(&mut self, r: &samp_proto::rpcs::session::ClientCheckRequest) {
        use samp_proto::rpcs::session::ClientCheckResponse;
        self.note(format!(
            "ClientCheck request type {:#x} arg {:#x} offset {} count {}",
            r.check_type, r.arg, r.offset, r.count
        ));
        if !bh::client_check_in_limits(r.offset, r.count) || r.check_type != 0x48 {
            return;
        }
        let arg = bh::client_check_time_arg(self.start.elapsed().as_millis() as u64);
        self.note(format!("ClientCheck reply type 0x48 arg {arg:#x} result 0x00"));
        self.net.send_rpc(
            &ClientCheckResponse { check_type: r.check_type, arg, result: 0 },
            samp_proto::raknet::Reliability::ReliableOrdered,
        );
    }

    /// RPC 81: ids ≤ 1000 of existing objects; the camera snaps there with a 100 ms move to itself.
    /// Mirrors samp.dll B 0x10019FA0.
    pub(super) fn attach_camera(&mut self, id: u16, game: &mut dyn GameAdapter) {
        if id > 1000 || self.objects.position(id, game).is_none() {
            return;
        }
        self.behaviour.spectate.applied = true;
        self.behaviour.attached = Some(id);
        self.note(format!("AttachCameraToObject {id}"));
        self.camera_follow(game);
    }

    /// Every frame: the camera follows the attached object. Mirrors samp.dll B 0x1009D6E0.
    pub(super) fn camera_follow(&mut self, game: &mut dyn GameAdapter) {
        let Some(id) = self.behaviour.attached else { return };
        let Some(p) = self.objects.position(id, game) else { return };
        if bh::valid_position(arr(p)) {
            report(self, "interpolate", game.interpolate(false, p, p, 100, CameraCut::Smooth));
        }
    }

    /// RPCs 157 / 158 end the attachment.
    pub(super) fn detach_camera(&mut self) {
        self.behaviour.attached = None;
    }
}
