//! Positions of flat panels in the room, and rays hitting them.

use glam::{Mat3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// A position and orientation. Panels face along their local +Z.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Quat,
}

impl Pose {
    pub const IDENTITY: Pose = Pose { pos: Vec3::ZERO, rot: Quat::IDENTITY };

    pub fn from_rows(m: &[[f32; 4]; 3]) -> Pose {
        let rot = Mat3::from_cols(
            Vec3::new(m[0][0], m[1][0], m[2][0]),
            Vec3::new(m[0][1], m[1][1], m[2][1]),
            Vec3::new(m[0][2], m[1][2], m[2][2]),
        );
        Pose { pos: Vec3::new(m[0][3], m[1][3], m[2][3]), rot: Quat::from_mat3(&rot).normalize() }
    }

    pub fn to_rows(self) -> [[f32; 4]; 3] {
        let r = Mat3::from_quat(self.rot);
        let row = |i: usize| [r.x_axis[i], r.y_axis[i], r.z_axis[i], self.pos[i]];
        [row(0), row(1), row(2)]
    }

    /// Apply `local`, given relative to `self`.
    pub fn then(self, local: Pose) -> Pose {
        Pose { pos: self.pos + self.rot * local.pos, rot: (self.rot * local.rot).normalize() }
    }

    pub fn inverse(self) -> Pose {
        let rot = self.rot.inverse();
        Pose { pos: rot * -self.pos, rot }
    }

    pub fn offset(self, local: Vec3) -> Pose {
        Pose { pos: self.pos + self.rot * local, rot: self.rot }
    }

    /// One step of a smooth approach to `target`. `lag` is roughly how many
    /// seconds behind it stays, whatever the frame rate.
    pub fn glide(self, target: Pose, dt: f32, lag: f32) -> Pose {
        if lag <= 0.0 {
            return target;
        }
        let t = 1.0 - (-dt / lag).exp();
        Pose { pos: self.pos.lerp(target.pos, t), rot: self.rot.slerp(target.rot, t).normalize() }
    }

    /// Too close to tell apart by eye.
    pub fn near(self, other: Pose) -> bool {
        self.pos.distance(other.pos) < 2e-4 && self.rot.dot(other.rot).abs() > 0.999_999
    }

    pub fn is_sane(self) -> bool {
        self.pos.is_finite() && self.rot.is_finite() && (self.rot.length() - 1.0).abs() < 0.01
    }

    /// The same spot and heading, but standing upright, as if looking straight
    /// ahead.
    pub fn level(self) -> Pose {
        Pose { rot: Pose::in_front_of(self, 0.0).rot, ..self }
    }

    /// An upright pose `distance` in front of a head, turned to face it.
    pub fn in_front_of(head: Pose, distance: f32) -> Pose {
        let look = head.rot * Vec3::NEG_Z;
        let mut flat = Vec3::new(look.x, 0.0, look.z);
        if flat.length() < 0.2 {
            // Looking straight up or down: use the top of the head instead.
            let up = head.rot * Vec3::Y * -look.y.signum();
            flat = Vec3::new(up.x, 0.0, up.z);
        }
        let dir = flat.normalize_or(Vec3::NEG_Z);
        Pose { pos: head.pos + dir * distance, rot: Quat::from_rotation_y(f32::atan2(-dir.x, -dir.z)) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

impl Ray {
    pub fn from_pose(p: Pose) -> Ray {
        Ray { origin: p.pos, dir: p.rot * Vec3::NEG_Z }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// 0,0 is the top left corner, 1,1 the bottom right.
    pub uv: Vec2,
    pub distance: f32,
    pub point: Vec3,
}

/// Where a ray meets the front of a panel of `size` metres.
pub fn hit_panel(ray: Ray, panel: Pose, size: Vec2) -> Option<Hit> {
    let hit = hit_plane(ray, panel, size)?;
    (hit.uv.cmpge(Vec2::ZERO).all() && hit.uv.cmple(Vec2::ONE).all()).then_some(hit)
}

/// Like `hit_panel`, but the point may be outside the panel's edges.
pub fn hit_plane(ray: Ray, panel: Pose, size: Vec2) -> Option<Hit> {
    let normal = panel.rot * Vec3::Z;
    let facing = ray.dir.dot(normal);
    if facing > -1e-3 {
        return None;
    }
    let distance = (panel.pos - ray.origin).dot(normal) / facing;
    if distance <= 0.0 {
        return None;
    }
    let point = ray.origin + ray.dir * distance;
    let local = panel.rot.inverse() * (point - panel.pos);
    let uv = Vec2::new(local.x / size.x + 0.5, 0.5 - local.y / size.y);
    Some(Hit { uv, distance, point })
}

/// Like `hit_panel` for a screen bent sideways around the viewer. `curve` is
/// the share of a full circle it wraps, `size.x` its width along the bend, and
/// the pose is the middle of its surface, all as SteamVR draws it.
pub fn hit_curved(ray: Ray, panel: Pose, size: Vec2, curve: f32) -> Option<Hit> {
    if curve < 1e-3 {
        return hit_panel(ray, panel, size);
    }
    let radius = size.x / (std::f32::consts::TAU * curve);
    let back = panel.rot.inverse();
    // Measured from the middle of the circle, which is in front of the screen.
    let from = back * (ray.origin - panel.pos) - Vec3::Z * radius;
    let dir = back * ray.dir;
    let (a, b) = (dir.x * dir.x + dir.z * dir.z, from.x * dir.x + from.z * dir.z);
    let c = from.x * from.x + from.z * from.z - radius * radius;
    let root = (b * b - a * c).max(0.0).sqrt();
    if a < 1e-9 || b * b < a * c {
        return None;
    }
    // The front of the screen is the inside of the circle, met on the way out.
    let distance = (root - b) / a;
    if distance <= 0.0 {
        return None;
    }
    let local = from + dir * distance;
    let angle = f32::atan2(local.x, -local.z);
    let uv = Vec2::new(angle * radius / size.x + 0.5, 0.5 - local.y / size.y);
    let on_it = uv.cmpge(Vec2::ZERO).all() && uv.cmple(Vec2::ONE).all();
    on_it.then(|| Hit { uv, distance, point: ray.origin + ray.dir * distance })
}

/// Pose for a thin strip running from `from` to `to`, turned towards `eye`.
pub fn beam_pose(from: Vec3, to: Vec3, eye: Vec3) -> Pose {
    let x = (to - from).normalize_or(Vec3::X);
    let mid = (from + to) * 0.5;
    let view = eye - mid;
    let z = (view - x * view.dot(x)).normalize_or(x.any_orthonormal_vector());
    let y = z.cross(x);
    Pose { pos: mid, rot: Quat::from_mat3(&Mat3::from_cols(x, y, z)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tilted() -> Pose {
        Pose { pos: Vec3::new(0.3, 1.4, -1.0), rot: Quat::from_euler(glam::EulerRot::YXZ, 0.4, -0.2, 0.1) }
    }

    #[test]
    fn rows_round_trip() {
        let p = tilted();
        let q = Pose::from_rows(&p.to_rows());
        assert!(p.pos.distance(q.pos) < 1e-5);
        assert!(p.rot.dot(q.rot).abs() > 0.99999);
    }

    #[test]
    fn ray_hits_the_corner_it_is_aimed_at() {
        let panel = tilted();
        let size = Vec2::new(1.6, 0.9);
        let top_right = panel.offset(Vec3::new(0.75, 0.40, 0.0)).pos;
        let origin = panel.offset(Vec3::new(0.2, -0.1, 2.0)).pos;
        let ray = Ray { origin, dir: (top_right - origin).normalize() };
        let hit = hit_panel(ray, panel, size).unwrap();
        assert!((hit.uv.x - (0.5 + 0.75 / 1.6)).abs() < 1e-4);
        assert!((hit.uv.y - (0.5 - 0.40 / 0.9)).abs() < 1e-4);
        assert!(hit.point.distance(top_right) < 1e-4);
    }

    #[test]
    fn curved_screen_is_hit_where_it_is_drawn() {
        let (panel, size, curve) = (tilted(), Vec2::new(1.6, 0.9), 0.2);
        let radius = size.x / (std::f32::consts::TAU * curve);
        for eye in [Vec3::new(0.3, 0.2, 0.6), Vec3::new(-0.4, -0.3, 2.5)] {
            for uv in [Vec2::new(0.02, 0.03), Vec2::new(0.5, 0.5), Vec2::new(0.8, 0.9), Vec2::new(0.98, 0.1)] {
                let angle = (uv.x - 0.5) * size.x / radius;
                let spot = Vec3::new(radius * angle.sin(), (0.5 - uv.y) * size.y, radius * (1.0 - angle.cos()));
                let spot = panel.offset(spot).pos;
                let origin = panel.offset(eye).pos;
                let ray = Ray { origin, dir: (spot - origin).normalize() };
                let hit = hit_curved(ray, panel, size, curve).unwrap();
                assert!(hit.uv.distance(uv) < 1e-3, "{uv} came out as {}", hit.uv);
                assert!(hit.point.distance(spot) < 1e-3);
            }
        }
        let away = Ray { origin: panel.offset(Vec3::Z).pos, dir: panel.rot * Vec3::Z };
        assert!(hit_curved(away, panel, size, curve).is_none());
        // A barely curved screen agrees with a flat one.
        let ray = Ray { origin: panel.offset(Vec3::new(0.1, 0.1, 1.5)).pos, dir: panel.rot * Vec3::new(0.2, -0.1, -1.0).normalize() };
        let (bent, flat) = (hit_curved(ray, panel, size, 0.002).unwrap(), hit_panel(ray, panel, size).unwrap());
        assert!(bent.uv.distance(flat.uv) < 0.01);
    }

    #[test]
    fn panel_is_not_hit_from_behind_or_past_its_edge() {
        let size = Vec2::ONE;
        let behind = Ray { origin: Vec3::new(0.0, 0.0, -1.0), dir: Vec3::Z };
        assert!(hit_panel(behind, Pose::IDENTITY, size).is_none());
        let past = Ray { origin: Vec3::new(0.6, 0.0, 1.0), dir: Vec3::NEG_Z };
        assert!(hit_panel(past, Pose::IDENTITY, size).is_none());
        assert!(hit_plane(past, Pose::IDENTITY, size).is_some());
    }

    #[test]
    fn a_grabbed_panel_keeps_its_place_in_the_hand() {
        let hand = Pose { pos: Vec3::new(0.2, 1.0, -0.3), rot: Quat::from_rotation_x(0.5) };
        let held = hand.inverse().then(tilted());
        let back = hand.then(held);
        assert!(back.pos.distance(tilted().pos) < 1e-5);
        assert!(back.rot.dot(tilted().rot).abs() > 0.99999);
    }

    #[test]
    fn gliding_arrives_at_the_same_pace_at_any_frame_rate() {
        let run = |fps: i32| {
            (0..fps / 5).fold(Pose::IDENTITY, |p, _| p.glide(tilted(), 1.0 / fps as f32, 0.16))
        };
        let (slow, fast) = (run(60), run(120));
        assert!(slow.pos.distance(fast.pos) < 0.01);
        assert!(!slow.near(tilted()));
        let done = (0..300).fold(Pose::IDENTITY, |p, _| p.glide(tilted(), 1.0 / 90.0, 0.16));
        assert!(done.near(tilted()));
    }

    #[test]
    fn in_front_faces_the_head_and_stays_upright() {
        for yaw in [0.0f32, 1.0, 2.5, -2.0] {
            let rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-0.6);
            let head = Pose { pos: Vec3::new(1.0, 1.7, 2.0), rot };
            let p = Pose::in_front_of(head, 1.5);
            let to_head = (head.pos - p.pos).normalize();
            assert!((p.rot * Vec3::Z).dot(to_head) > 0.999);
            assert!((p.rot * Vec3::Y).dot(Vec3::Y) > 0.999);
            assert!((rot * Vec3::NEG_Z).dot(-to_head) > 0.5);
        }
    }

    #[test]
    fn beam_runs_along_the_ray() {
        let (a, b) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.5, 1.5, -2.0));
        let p = beam_pose(a, b, Vec3::new(0.0, 1.7, 0.2));
        let half = a.distance(b) / 2.0;
        assert!(p.offset(Vec3::X * half).pos.distance(b) < 1e-4);
        assert!(p.offset(Vec3::X * -half).pos.distance(a) < 1e-4);
        assert!((p.rot * Vec3::Z).dot(Vec3::new(0.0, 1.7, 0.2) - p.pos) > 0.0);
    }
}
