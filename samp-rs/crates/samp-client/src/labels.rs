//! 3D text labels (RPC 36 show, RPC 58 hide): the records and the per-frame placement, shared by the DLL and the
//! hosted client. The game side (the head of an attached player, the matrix of an attached vehicle, the
//! line-of-sight test) comes from [`LabelWorld`]. Mirrors samp.dll 0x10001350; spec: world-entities.md §36.

use std::collections::BTreeMap;

use samp_proto::rpcs::world as rw;
use samp_ui::text::{KeyNameExpander, LABEL_KEY_EXPANSION_MAX_OUTPUT, expand_key_names_limit};

use crate::ui::render::LabelDraw;
use crate::worldents::{MAX_LABELS, dist3, label_argb};

/// A label as the server sent it.
#[derive(Clone, Debug)]
pub struct Label {
    pub colour: u32,
    pub pos: [f32; 3],
    pub draw_distance: f32,
    pub los: bool,
    pub player: u16,
    pub vehicle: u16,
    pub text: Vec<u8>,
}

/// What label placement needs from the game.
pub trait LabelWorld {
    /// The head of a streamed-in player (bone 8).
    fn player_head(&self, id: u16) -> Option<[f32; 3]>;
    /// The matrix of a streamed-in vehicle as (right, forward, up, position).
    fn vehicle_axes(&self, id: u16) -> Option<[[f32; 3]; 4]>;
    /// Whether nothing blocks the line from the label to the camera (buildings and objects).
    fn clear_to_camera(&mut self, pos: [f32; 3]) -> bool;
}

/// The labels, keyed by wire id.
#[derive(Default)]
pub struct Labels {
    pub map: BTreeMap<u16, Label>,
}

impl Labels {
    /// RPC 36: ids past [`MAX_LABELS`] are dropped. The text is stored as received (colour codes stay for the
    /// painter's colour wrapper); a text shorter than 400 chars with `~k~` gets GTA's key-name expansion, kept if
    /// it fits in 399 chars.
    pub fn show(&mut self, l: &rw::PlayerShowTextLabel, expander: &dyn KeyNameExpander) {
        if l.label_id >= MAX_LABELS {
            return;
        }
        let p = l.position;
        self.map.insert(
            l.label_id,
            Label {
                colour: l.colour,
                pos: [p.x, p.y, p.z],
                draw_distance: l.draw_distance,
                los: l.test_los != 0,
                player: l.attached_player_id,
                vehicle: l.attached_vehicle_id,
                text: expand_key_names_limit(&l.text, expander, LABEL_KEY_EXPANSION_MAX_OUTPUT),
            },
        );
    }

    /// RPC 58.
    pub fn hide(&mut self, id: u16) {
        self.map.remove(&id);
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The labels to draw this frame. A label on a player sits at the head plus the offset, raised by 5 % of its
    /// distance to the camera, and is not drawn for the local player; a label on a vehicle takes the offset in
    /// the vehicle's frame (player attachment wins). Past the draw distance, or behind something when the label
    /// asks for the line-of-sight test (one test per label and frame), it is skipped.
    pub fn draws(&self, local: Option<u16>, cam: [f32; 3], world: &mut dyn LabelWorld) -> Vec<LabelDraw> {
        let mut out = Vec::new();
        for l in self.map.values() {
            let pos = if l.player != rw::INVALID_ID {
                if Some(l.player) == local || l.player >= 1004 {
                    continue;
                }
                let Some(head) = world.player_head(l.player) else { continue };
                let mut p = [head[0] + l.pos[0], head[1] + l.pos[1], head[2] + l.pos[2]];
                p[2] += 0.05 * dist3(p, cam);
                p
            } else if l.vehicle != rw::INVALID_ID {
                let Some([r, f, u, o]) = world.vehicle_axes(l.vehicle) else { continue };
                [0, 1, 2].map(|i| o[i] + r[i] * l.pos[0] + f[i] * l.pos[1] + u[i] * l.pos[2])
            } else {
                l.pos
            };
            if dist3(pos, cam) > l.draw_distance {
                continue;
            }
            if l.los && !world.clear_to_camera(pos) {
                continue;
            }
            out.push(LabelDraw { pos, text: l.text.clone(), argb: label_argb(l.colour) });
        }
        out
    }

    /// One status line per label.
    pub fn status_lines(&self, out: &mut Vec<String>) {
        for (id, l) in &self.map {
            out.push(format!(
                "label id={id} colour={:08x} pos={:.3},{:.3},{:.3} dd={:.1} los={} player={} vehicle={} text={:?}",
                l.colour,
                l.pos[0],
                l.pos[1],
                l.pos[2],
                l.draw_distance,
                u8::from(l.los),
                l.player,
                l.vehicle,
                String::from_utf8_lossy(&l.text)
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samp_proto::types::Vec3;
    use samp_ui::text::NoExpansion;

    struct World {
        blocked: bool,
    }

    impl LabelWorld for World {
        fn player_head(&self, id: u16) -> Option<[f32; 3]> {
            (id == 3).then_some([10.0, 0.0, 1.0])
        }
        fn vehicle_axes(&self, id: u16) -> Option<[[f32; 3]; 4]> {
            (id == 7).then_some([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [20.0, 0.0, 0.0]])
        }
        fn clear_to_camera(&mut self, _pos: [f32; 3]) -> bool {
            !self.blocked
        }
    }

    fn label(id: u16, pos: [f32; 3], player: u16, vehicle: u16, los: bool) -> rw::PlayerShowTextLabel {
        rw::PlayerShowTextLabel {
            label_id: id,
            colour: 0x11223344,
            position: Vec3 { x: pos[0], y: pos[1], z: pos[2] },
            draw_distance: 50.0,
            test_los: u8::from(los),
            attached_player_id: player,
            attached_vehicle_id: vehicle,
            text: b"hi".to_vec(),
        }
    }

    #[test]
    fn placement() {
        let mut ls = Labels::default();
        let none = rw::INVALID_ID;
        ls.show(&label(1, [1.0, 2.0, 3.0], none, none, false), &NoExpansion);
        ls.show(&label(2, [0.0, 0.0, 0.5], 3, none, false), &NoExpansion);
        ls.show(&label(3, [1.0, 0.0, 0.0], none, 7, false), &NoExpansion);
        ls.show(&label(4, [0.0; 3], 0, none, false), &NoExpansion);
        ls.show(&label(5, [200.0, 0.0, 0.0], none, none, false), &NoExpansion);
        ls.show(&label(6, [2.0, 0.0, 0.0], none, none, true), &NoExpansion);
        ls.show(&label(MAX_LABELS, [0.0; 3], none, none, false), &NoExpansion);
        assert_eq!(ls.len(), 6);
        let mut w = World { blocked: true };
        let d = ls.draws(Some(0), [0.0; 3], &mut w);
        let pos: Vec<[f32; 3]> = d.iter().map(|l| l.pos).collect();
        let head = [10.0f32, 0.0, 1.5];
        let raised = head[2] + 0.05 * dist3(head, [0.0; 3]);
        assert_eq!(pos, vec![[1.0, 2.0, 3.0], [10.0, 0.0, raised], [20.0, 1.0, 0.0]]);
        assert_eq!(d[0].argb, 0x4411_2233);
        w.blocked = false;
        assert_eq!(ls.draws(Some(0), [0.0; 3], &mut w).len(), 4);
        ls.hide(1);
        assert_eq!(ls.len(), 5);
    }
}
