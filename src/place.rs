//! Where a panel is and what it holds on to: the room, or a hand or tracker.

use crate::space::Pose;
use glam::{Quat, Vec3};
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

/// How far a device may move or turn before a following panel comes along.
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

/// While its hand points at a panel, only a turn this big counts.
const AIMING_DEGREES: f32 = 60.0;
/// The hand has stopped once it stays within this much for so many seconds.
const STILL: Leash = Leash { metres: 0.025, degrees: 6.0 };
const STILL_FOR: f32 = 0.35;
/// Someone who stays further off than this for so long is on the move, and
/// the panel goes with them before they stop.
const AWAY: Leash = Leash { metres: 0.6, degrees: 90.0 };
const AWAY_FOR: f32 = 0.3;

/// How a following panel is getting along. It stays put while the hand
/// gestures, reaches for something or types. Only when the hand has settled
/// somewhere past the leash, or has gone right away, does the panel glide to
/// its place beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Chase {
    /// The device when the panel last had its place beside it.
    from: Option<Pose>,
    /// Keeping up with a device on the move.
    going: bool,
    /// Where the device last seemed to stop, and for how long it has.
    near: Option<Pose>,
    still: f32,
    away: f32,
    /// How fast the panel moves and turns, a second.
    speed: Vec3,
    spin: Vec3,
    /// How long it has been moving, so that it can set off gently.
    moving: f32,
}

fn apart(a: Pose, b: Pose, by: Leash) -> bool {
    a.pos.distance(b.pos) > by.metres || a.rot.angle_between(b.rot).to_degrees() > by.degrees
}

impl Chase {
    /// Whether the panel should head for the device's side now.
    fn follow(&mut self, device: Pose, leash: Leash, dt: f32) -> bool {
        let Some(from) = self.from else {
            self.from = Some(device);
            return true;
        };
        if !self.going && !apart(device, from, leash) {
            (self.near, self.still, self.away) = (None, 0.0, 0.0);
            return false;
        }
        if self.near.is_none_or(|n| apart(device, n, STILL)) {
            (self.near, self.still) = (Some(device), 0.0);
        }
        self.still += dt;
        if self.still > STILL_FOR {
            // One last goal, so that trembling does not keep it moving.
            let (speed, spin, moving) = (self.speed, self.spin, self.moving);
            *self = Chase { from: Some(device), speed, spin, moving, ..Chase::default() };
            return true;
        }
        self.away = if apart(device, from, AWAY) { self.away + dt } else { 0.0 };
        self.going |= self.away > AWAY_FOR;
        self.going
    }

    /// One step towards `goal` that speeds up and slows down gently and never
    /// overshoots, whatever the frame rate.
    fn step(&mut self, at: Pose, goal: Pose, dt: f32, lag: f32) -> Pose {
        self.moving += dt;
        let pace = 2.0 / (lag * 1.8).max(0.06) * (self.moving / lag.max(dt)).min(1.0);
        let ease = |off: Vec3, speed: &mut Vec3| {
            let push = (*speed + off * pace) * dt;
            let fade = (-pace * dt).exp();
            *speed = (*speed - push * pace) * fade;
            (off + push) * fade
        };
        let mut turn = at.rot * goal.rot.inverse();
        if turn.w < 0.0 {
            // The short way round.
            turn = -turn;
        }
        let pos = goal.pos + ease(at.pos - goal.pos, &mut self.speed);
        let off = ease(turn.to_scaled_axis(), &mut self.spin);
        Pose { pos, rot: (Quat::from_scaled_axis(off) * goal.rot).normalize() }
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
    /// Where the person was, upright, when this was the right place for it.
    /// Only for a panel in the room. None is not known.
    pub home: Option<Pose>,
    /// The device it follows is a hand that points at it. It then comes
    /// along only for a big turn, or it would run away from the pointer.
    pub aimed_at: bool,
    chase: Chase,
}

impl Placement {
    pub fn new(pose: Option<Pose>, anchor: Anchor) -> Placement {
        Placement { pose, target: None, carried: false, anchor, leash: Leash::default(), home: None, aimed_at: false, chase: Chase::default() }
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

    /// Puts it down at once, somewhere new.
    pub fn put(&mut self, pose: Pose) {
        self.stop_at(pose);
        self.home = None;
    }

    /// Takes it along with the person, who is at `to` now, so that they see
    /// it where they did from its home.
    pub fn recenter(&mut self, to: Pose) {
        if let Some(home) = self.home.replace(to) {
            let by = |p: Pose| to.then(home.inverse().then(p));
            self.pose = self.pose.map(by);
            self.target = self.target.map(by);
        }
    }

    fn stop_at(&mut self, pose: Pose) {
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
        self.chase = Chase::default();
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
                            _ => self.stop_at(goal),
                        }
                    }
                }
                Anchor::Follow { device, offset } => {
                    if let Some(d) = find(device) {
                        let degrees = if self.aimed_at { self.leash.degrees.max(AIMING_DEGREES) } else { self.leash.degrees };
                        if self.chase.follow(d, Leash { degrees, ..self.leash }, dt) {
                            self.target = Some(d.then(*offset));
                        }
                    }
                }
            }
        }
        let follows = !self.carried && matches!(self.anchor, Anchor::Follow { .. });
        if let (Some(p), Some(t)) = (self.pose, self.target) {
            let next = if follows { self.chase.step(p, t, dt, lag) } else { p.glide(t, dt, lag) };
            if next.near(t) && !self.carried && !self.chase.going {
                self.stop_at(t);
                (self.chase.speed, self.chase.spin, self.chase.moving) = Default::default();
            } else {
                self.pose = Some(next);
            }
        } else if self.pose.is_none() {
            self.pose = self.target;
        }
        self.pose != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn following(device: Pose) -> Placement {
        let mut p = Placement::new(Some(at(0.3)), Anchor::Room);
        p.attach(Anchor::Follow { device: "left".into(), offset: Pose::IDENTITY }, |_| Some(device));
        settle(&mut p, device);
        p
    }

    #[test]
    fn follow_ignores_small_moves_and_ends_up_in_its_place_after_big_ones() {
        let mut p = following(at(0.0));
        assert!(p.pose().unwrap().near(at(0.3)), "attaching must not move it");
        settle(&mut p, at(0.1));
        assert!(p.pose().unwrap().near(at(0.3)));
        let moved = Pose { pos: Vec3::new(1.0, 0.2, 0.0), rot: Quat::from_rotation_y(1.0) };
        settle(&mut p, moved);
        assert!(p.pose().unwrap().near(moved.then(at(0.3))), "turned along, and just as far away as before");
    }

    #[test]
    fn follow_turns_with_the_hand_unless_the_hand_is_aiming() {
        let turned = |a: f32| Pose { rot: Quat::from_rotation_x(a), ..at(0.0) };
        let mut p = following(turned(0.0));
        settle(&mut p, turned(0.5));
        assert!(p.pose().unwrap().near(turned(0.5).then(at(0.3))));
        p.aimed_at = true;
        settle(&mut p, turned(1.3));
        assert!(p.pose().unwrap().near(turned(0.5).then(at(0.3))));
        settle(&mut p, turned(1.8));
        assert!(p.pose().unwrap().near(turned(1.8).then(at(0.3))));
    }

    #[test]
    fn following_is_smooth() {
        // Without any lag it is meant to jump, so then only where it ends up counts.
        for lag in [0.0, 0.16, 0.5] {
            let mut p = following(at(0.0));
            let hand = |t: f32| Pose { pos: Vec3::X * (t.min(1.0) * 0.8), rot: Quat::from_rotation_y(t.min(1.0)) };
            let (mut last, mut speed) = (p.pose().unwrap(), 0.0f32);
            for i in 0..600 {
                p.update(DT, lag, |_| Some(hand(i as f32 * DT)));
                let now = p.pose().unwrap();
                let next = now.pos.distance(last.pos) / DT;
                assert!(lag == 0.0 || (next - speed).abs() < 0.3, "lag {lag}, frame {i}: {speed} to {next} m/s");
                (last, speed) = (now, next);
            }
            assert!(last.near(hand(1.0).then(at(0.3))), "arrives");
            // A trembling hand does not make it tremble.
            for i in 0..200 {
                let shake = Pose { pos: hand(1.0).pos + Vec3::Y * 0.01 * (i as f32).sin(), ..hand(1.0) };
                assert!(!p.update(DT, lag, |_| Some(shake)));
            }
        }
    }

    #[test]
    fn gestures_that_come_back_do_not_move_it() {
        let mut p = following(at(0.0));
        // Ten seconds of waving about, up to half a metre and 70 degrees off.
        for i in 0..900 {
            let t = i as f32 * DT;
            let hand = Pose { pos: Vec3::new(0.35 * (2.0 * t).sin(), 0.35 * (3.1 * t).sin(), 0.0), rot: Quat::from_rotation_y(1.2 * (2.6 * t).sin()) };
            assert!(!p.update(DT, 0.16, |_| Some(hand)), "moved after {t} s");
        }
    }

    #[test]
    fn keeps_up_with_someone_walking() {
        let mut p = following(at(0.0));
        for i in 0..360 {
            p.update(DT, 0.16, |_| Some(at(i as f32 * DT)));
        }
        assert!((p.pose().unwrap().pos.x - 4.3).abs() < 0.5, "{:?}", p.pose());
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
