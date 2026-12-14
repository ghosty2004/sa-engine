//! The local player's aim (203) on the hosted client, as the DLL client's `combatclient`: on foot after the 207
//! (sharing its duplicate gate), in a car with the 200 / 211 (through the in-car duplicate gate), and while
//! spectating after the 212.

use sa_samp_api::peds::PedSnapshot;
use sa_samp_api::{GameAdapter, PedRef, Vec3, VehicleRef};
use samp_proto::sync::policy::ARMED_VEHICLE_MODELS;
use samp_proto::time::Instant;

use super::HostedClient;
use crate::combat::{self, AimContext, AimSample};

impl HostedClient {
    /// What the 203 builder reads: the active camera, the player's look pitch and its current weapon's state and clip.
    fn aim_sample(game: &dyn GameAdapter, me: PedRef, s: &PedSnapshot) -> AimSample {
        let cam = game.camera();
        let a = |v: Vec3| [v.x, v.y, v.z];
        let weapon =
            game.ped_weapons(me).ok().and_then(|w| w.get(usize::from(s.weapon_slot)).copied()).unwrap_or_default();
        AimSample {
            cam_mode: cam.mode as u8,
            front: a(cam.front),
            source: a(cam.source),
            aim_z: game.look_pitch(me).unwrap_or(0.0),
            fov: cam.fov,
            aspect_ratio: cam.aspect_ratio,
            weapon_state: weapon.state,
            clip: weapon.ammo_in_clip,
        }
    }

    /// The on-foot 203, after the 207: 100 ms (the server's weapon rate with lag-comp selector 2) while the fire or
    /// aim key is held, else 1000 ms.
    pub(super) fn aim_on_foot(&mut self, game: &dyn GameAdapter, me: PedRef, s: &PedSnapshot, keys: u16, now: Instant) {
        let interval = combat::aim_interval(AimContext::OnFoot { keys }, self.others.lag_comp, self.weapon_rate);
        if self.aim.due(now, interval) {
            self.send_aim_gated(game, me, s, now);
        }
    }

    /// The spectator's 203, right after a 212: more than twice the on-foot interval since the last attempt.
    pub(super) fn aim_spectating(
        &mut self,
        game: &dyn GameAdapter,
        on_foot_interval: std::time::Duration,
        now: Instant,
    ) {
        let Some(me) = game.local_player() else { return };
        let Ok(s) = game.ped_snapshot(me) else { return };
        let ms = u32::try_from(on_foot_interval.as_millis()).unwrap_or(u32::MAX);
        let ctx = AimContext::Spectating { on_foot_interval_ms: ms };
        if self.aim.due(now, combat::aim_interval(ctx, self.others.lag_comp, self.weapon_rate)) {
            self.send_aim_gated(game, me, &s, now);
        }
    }

    /// The on-foot duplicate gate: identical to the last 203 within the 207's window → not sent.
    fn send_aim_gated(&mut self, game: &dyn GameAdapter, me: PedRef, s: &PedSnapshot, now: Instant) {
        let a = combat::build_aim(&Self::aim_sample(game, me, s));
        if let Some(a) = self.aim.gate_on_foot(&mut self.sender, a, now) {
            self.net.send_sync(&a);
        }
    }

    /// The in-car 203: a driver sends one after each 200 of an armed vehicle and otherwise every 1000 ms, as a
    /// passenger does (samp's passenger drive-by is not on the hosted client); through the in-car duplicate gate.
    pub(super) fn aim_in_car(
        &mut self,
        game: &dyn GameAdapter,
        me: PedRef,
        v: VehicleRef,
        s: &PedSnapshot,
        driver_sent: bool,
        now: Instant,
    ) {
        if !self.vehicles.values().any(|r| *r == v) {
            return;
        }
        let Ok(vs) = game.vehicle_snapshot(v) else { return };
        let driver = vs.driver == Some(me);
        if !driver && !vs.passengers.contains(&Some(me)) {
            return;
        }
        let armed = driver_sent && u16::try_from(vs.model.0).is_ok_and(|m| ARMED_VEHICLE_MODELS.contains(&m));
        let due = if armed {
            self.aim.due(now, std::time::Duration::ZERO)
        } else {
            let ctx = if driver { AimContext::Driver } else { AimContext::Passenger { drive_by: false } };
            self.aim.due(now, combat::aim_interval(ctx, self.others.lag_comp, self.weapon_rate))
        };
        if !due {
            return;
        }
        let a = combat::build_aim(&Self::aim_sample(game, me, s));
        if self.in_car_dup.offer_sync(now, &a) {
            self.net.send_sync(&a);
        }
    }
}
