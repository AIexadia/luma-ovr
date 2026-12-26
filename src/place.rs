//! Where a panel is and what it holds on to: the room, or a hand or tracker.

use crate::space::Pose;
use glam::Quat;
use serde::{Deserialize, Serialize};

/// `device` is "left", "right" or a tracker's serial number. `offset` is the
/// panel as seen from that device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Anchor {
    #[default]
    Room,
    /// Fixed to the device.
    Locked { device: String, offset: Pose },
    /// Comes along with the device, but holds still for small movements.
    Follow { device: String, offset: Pose },
}

impl Anchor {
    pub fn device(&self) -> Option<&str> {
        match self {
            Anchor::Room => None,
            Anchor::Locked { device, .. } | Anchor::Follow { device, .. } => Some(device),
        }
    }
}

/// How far a following panel may be left behind before it is pulled along.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leash {
    pub metres: f32,
    pub degrees: f32,
}

impl Default for Leash {
    fn default() -> Self {
        Leash { metres: 0.12, degrees: 18.0 }
    }
}

/// `pose` is where the panel is drawn now. Save `anchor` and `rest` to put it
/// back later.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pose: Option<Pose>,
    target: Option<Pose>,
    carried: bool,
    pub anchor: Anchor,
    pub leash: Leash,
}

impl Placement {
    pub fn new(pose: Option<Pose>, anchor: Anchor) -> Placement {
        Placement { pose, target: None, carried: false, anchor, leash: Leash::default() }
    }

    /// None until the panel has been put somewhere, or its device is seen.
    pub fn pose(&self) -> Option<Pose> {
        self.pose
    }

    /// Where the panel is headed, or is.
    pub fn rest(&self) -> Option<Pose> {
        self.target.or(self.pose)
    }

    /// True while a hand holds it.
    pub fn carried(&self) -> bool {
        self.carried
    }

    /// Puts it down at once.
    pub fn put(&mut self, pose: Pose) {
        self.pose = Some(pose);
        self.target = None;
    }

    /// Shifts it without disturbing a glide.
    pub fn nudge(&mut self, by: glam::Vec3) {
        self.pose = self.pose.map(|p| p.offset(by));
        self.target = self.target.map(|p| p.offset(by));
    }

    /// Called every frame while a hand carries it.
    pub fn carry_to(&mut self, pose: Pose) {
        self.carried = true;
        self.target = Some(pose);
    }

    /// The hand let go: it stays with its device at the new offset.
    pub fn drop_it(&mut self, find: impl Fn(&str) -> Option<Pose>) {
        self.carried = false;
        self.settle(find);
    }

    /// Changes what it holds on to, without moving it.
    pub fn attach(&mut self, anchor: Anchor, find: impl Fn(&str) -> Option<Pose>) {
        self.anchor = anchor;
        self.settle(find);
    }

    /// Makes where it is now the place it keeps, after a `put` or `nudge`.
    pub fn settle(&mut self, find: impl Fn(&str) -> Option<Pose>) {
        let Some(rest) = self.rest() else { return };
        if let Anchor::Locked { device, offset } | Anchor::Follow { device, offset } = &mut self.anchor {
            if let Some(d) = find(device) {
                *offset = d.inverse().then(rest);
            }
        }
    }

    /// Moves one frame. `find` gives a device's pose; while it is missing (a
    /// controller asleep) the panel waits where it was. True if it moved.
    pub fn update(&mut self, dt: f32, lag: f32, find: impl Fn(&str) -> Option<Pose>) -> bool {
        let before = self.pose;
        if !self.carried {
            match &self.anchor {
                Anchor::Room => {}
                Anchor::Locked { device, offset } => {
                    if let Some(goal) = find(device).map(|d| d.then(*offset)) {
                        // A drop settles first, then it is rigid.
                        match (self.target, self.pose) {
                            (Some(_), Some(p)) if !p.near(goal) => self.target = Some(goal),
                            _ => self.put(goal),
                        }
                    }
                }
                Anchor::Follow { device, offset } => {
                    if let Some(goal) = find(device).map(|d| d.then(*offset)) {
                        match self.rest() {
                            Some(at) => {
                                let next = pull(at, goal, self.leash);
                                if !next.near(at) {
                                    self.target = Some(next);
                                }
                            }
                            None => self.put(goal),
                        }
                    }
                }
            }
        }
        if let (Some(p), Some(t)) = (self.pose, self.target) {
            let next = p.glide(t, dt, lag);
            if next.near(t) && !self.carried {
                self.put(t);
            } else {
                self.pose = Some(next);
            }
        } else if self.pose.is_none() {
            self.pose = self.target;
        }
        self.pose != before
    }
}

/// The nearest pose to `at` that is within the leash of `goal`.
fn pull(at: Pose, goal: Pose, leash: Leash) -> Pose {
    let away = at.pos - goal.pos;
    let pos = goal.pos + away.clamp_length_max(leash.metres);
    let angle = goal.rot.angle_between(at.rot);
    let max = leash.degrees.to_radians();
    let rot: Quat = if angle > max { goal.rot.slerp(at.rot, max / angle).normalize() } else { at.rot };
    Pose { pos, rot }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    const DT: f32 = 1.0 / 90.0;

    fn at(x: f32) -> Pose {
        Pose { pos: Vec3::new(x, 0.0, 0.0), rot: Quat::IDENTITY }
    }

    fn settle(p: &mut Placement, device: Pose) {
        for _ in 0..400 {
            p.update(DT, 0.1, |_| Some(device));
        }
    }

    #[test]
    fn locked_moves_rigidly_and_waits_for_a_sleeping_device() {
        let mut p = Placement::new(Some(at(1.0)), Anchor::Room);
        p.attach(Anchor::Locked { device: "left".into(), offset: Pose::IDENTITY }, |_| Some(at(0.4)));
        p.update(DT, 0.1, |_| Some(at(0.4)));
        assert!(p.pose().unwrap().near(at(1.0)), "attaching must not move it");
        p.update(DT, 0.1, |_| Some(at(2.0)));
        assert!(p.pose().unwrap().near(at(2.6)));
        assert!(!p.update(DT, 0.1, |_| None));
        assert!(p.pose().unwrap().near(at(2.6)));
    }

    #[test]
    fn follow_ignores_small_moves_and_comes_along_for_big_ones() {
        let mut p = Placement::new(Some(at(0.0)), Anchor::Room);
        p.attach(Anchor::Follow { device: "left".into(), offset: Pose::IDENTITY }, |_| Some(at(0.0)));
        settle(&mut p, at(0.1));
        assert!(p.pose().unwrap().near(at(0.0)));
        settle(&mut p, at(1.0));
        assert!((p.pose().unwrap().pos.x - 0.88).abs() < 1e-3);
        let turned = Pose { rot: Quat::from_rotation_y(1.0), ..at(1.0) };
        settle(&mut p, turned);
        let off = p.pose().unwrap().rot.angle_between(turned.rot).to_degrees();
        assert!((off - 18.0).abs() < 0.5, "{off}");
    }

    #[test]
    fn carrying_a_locked_panel_gives_it_a_new_offset() {
        let mut p = Placement::new(Some(at(1.0)), Anchor::Room);
        p.attach(Anchor::Locked { device: "left".into(), offset: Pose::IDENTITY }, |_| Some(at(0.0)));
        p.carry_to(at(3.0));
        p.update(DT, 0.1, |_| Some(at(0.0)));
        p.drop_it(|_| Some(at(0.0)));
        settle(&mut p, at(0.5));
        assert!(p.pose().unwrap().near(at(3.5)));
    }
}
