//! Lining a screen up with its neighbours while it is being placed. Only used
//! for screens that have snapping switched on.

use crate::space::Pose;
use glam::{Quat, Vec2, Vec3};

const REACH: f32 = 0.12;
const GAP: f32 = 0.02;
const LEVEL_WITHIN: f32 = 10.0;

/// Where `pose` should go. `others` are the poses and sizes of other screens.
pub fn snap(pose: Pose, size: Vec2, others: &[(Pose, Vec2)]) -> Pose {
    let mut best: Option<(f32, Pose)> = None;
    for &(p, s) in others {
        let (dx, dy) = ((s.x + size.x) / 2.0 + GAP, (s.y + size.y) / 2.0 + GAP);
        let (top, side) = ((s.y - size.y) / 2.0, (s.x - size.x) / 2.0);
        // Beside it, level with its middle, top or bottom; or above and below.
        let beside = [-dx, dx].into_iter().flat_map(|x| [0.0, top, -top].map(|y| Vec3::new(x, y, 0.0)));
        let stacked = [-dy, dy].into_iter().flat_map(|y| [0.0, side, -side].map(|x| Vec3::new(x, y, 0.0)));
        for spot in beside.chain(stacked) {
            let to = p.offset(spot);
            let off = to.pos.distance(pose.pos);
            let turned = to.rot.angle_between(pose.rot).to_degrees();
            if off < REACH && turned < 35.0 && best.is_none_or(|(b, _)| off < b) {
                best = Some((off, to));
            }
        }
    }
    best.map_or_else(|| level(pose), |(_, p)| p)
}

/// Stands a nearly upright screen exactly upright.
fn level(p: Pose) -> Pose {
    let out = p.rot * Vec3::Z;
    let upright = Quat::from_rotation_y(f32::atan2(out.x, out.z));
    if upright.angle_between(p.rot).to_degrees() < LEVEL_WITHIN { Pose { rot: upright, ..p } } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_beside_a_near_neighbour_and_nowhere_else() {
        let size = Vec2::new(1.0, 0.6);
        let turned = Quat::from_rotation_y(0.7);
        let there = Pose { pos: Vec3::new(1.0, 1.5, -2.0), rot: turned };
        let near = Pose { rot: turned * Quat::from_rotation_x(0.2), ..there.offset(Vec3::new(1.05, 0.03, 0.04)) };
        let to = snap(near, size, &[(there, size)]);
        assert!(to.near(there.offset(Vec3::new(1.02, 0.0, 0.0))));
        let far = Pose { rot: Quat::from_rotation_x(0.5), ..there.offset(Vec3::new(1.4, 0.0, 0.0)) };
        assert_eq!(snap(far, size, &[(there, size)]), far);
    }

    #[test]
    fn small_ones_line_up_with_the_top_of_big_ones() {
        let big = (Pose::IDENTITY, Vec2::new(2.0, 1.2));
        let size = Vec2::new(1.0, 0.6);
        let p = Pose::IDENTITY.offset(Vec3::new(1.5, 0.33, 0.0));
        assert!(snap(p, size, &[big]).pos.distance(Vec3::new(1.52, 0.3, 0.0)) < 1e-4);
    }

    #[test]
    fn straightens_a_slightly_tilted_screen() {
        let p = Pose { pos: Vec3::ONE, rot: Quat::from_rotation_y(0.4) * Quat::from_rotation_z(0.1) };
        assert!(snap(p, Vec2::ONE, &[]).rot.angle_between(Quat::from_rotation_y(0.4)) < 1e-3);
    }
}
