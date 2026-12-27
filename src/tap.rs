//! Recognising a double tap of one controller behind the other wrist, from
//! examples the wearer recorded. Controllers cannot feel the tap itself. What
//! they show is a quick move towards the arm that stops short.

use crate::space::Pose;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Examples to record. No two taps are alike, and these show by how much.
pub const TAKES: usize = 5;

/// Seconds over which speed is measured. Long enough to smooth out jitter.
const SPAN: f64 = 0.032;
/// Metres a second at which a hand counts as moving.
const MOVING: f32 = 0.12;
/// A move is over when it slows to this share of its top speed, or turns.
const OVER: f32 = 0.25;
/// The least that counts as a tap: metres a second, metres, and at most this
/// many seconds from top speed to standing still.
const TAP_SPEED: f32 = 0.2;
const TAP_TRAVEL: f32 = 0.02;
const TAP_STOP: f32 = 0.12;
/// Seconds between the two taps.
const GAP: std::ops::Range<f32> = 0.08..1.0;
/// Metres the hand must lift off in between, and may land apart.
const LIFT: f32 = 0.01;
const APART: f32 = 0.08;
/// Controllers closer to the eyes than this, in metres, are held up to them.
const EYES: f32 = 0.3;
/// A frame longer than this lost too much to go on from.
const STALL: f32 = 0.06;

/// One tap: where the tapping controller was, as seen from the other one, how
/// fast it arrived and how many seconds it took to stop.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tap {
    pub at: Pose,
    pub speed: f32,
    pub stop: f32,
    /// Where the other controller was, as seen from the head, for gestures
    /// that only count in one place there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<Pose>,
}

/// Both controllers are up at the eyes. `slack` in metres makes it easier.
pub fn at_eyes(head: Pose, hands: [Option<Pose>; 2], slack: f32) -> bool {
    hands.iter().all(|h| h.is_some_and(|h| h.pos.distance(head.pos) < EYES + slack))
}

/// Two taps and the seconds between them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub taps: [Tap; 2],
    pub gap: f32,
}

impl Take {
    pub fn is_sane(&self) -> bool {
        let good = |v: f32| v.is_finite() && v > 0.0;
        good(self.gap) && self.taps.iter().all(|t| t.at.is_sane() && good(t.speed) && t.stop.is_finite() && t.face.is_none_or(Pose::is_sane))
    }

    /// Clearly the same gesture, only not done identically.
    fn resembles(&self, other: &Take) -> bool {
        let ratio = |a: f32, b: f32, most: f32| (a / b).ln().abs() < most.ln();
        let close = |a: Pose, b: Pose| a.pos.distance(b.pos) < 0.09 && a.rot.angle_between(b.rot) < 1.0;
        let same = |a: &Tap, b: &Tap| {
            close(a.at, b.at) && ratio(a.speed, b.speed, 2.5) && a.face.zip(b.face).is_none_or(|(a, b)| close(a, b))
        };
        same(&self.taps[0], &other.taps[0]) && same(&self.taps[1], &other.taps[1]) && ratio(self.gap, other.gap, 2.0)
    }
}

struct Sample {
    time: f64,
    at: Pose,
    /// The tapping and the other hand in the room.
    room: [Vec3; 2],
    face: Option<Pose>,
}

/// A move in one direction that is still going on.
struct Stroke {
    from: Vec3,
    dir: Vec3,
    peak: f32,
    peaked: f64,
    /// Top speed of each hand in the room.
    room: [f32; 2],
}

/// A tap with what is needed to pair it with the next.
struct Landed {
    tap: Tap,
    time: f64,
    from: Vec3,
    dir: Vec3,
}

/// Watches one controller tap near the other.
#[derive(Default)]
pub struct Tracker {
    time: f64,
    recent: VecDeque<Sample>,
    stroke: Option<Stroke>,
    landed: VecDeque<Landed>,
    speed: f32,
    /// The controllers are tapped together, so either may be the one that moves.
    together: bool,
}

/// How far a spot is from the forearm, which runs back from the controller.
/// Only used to tell towards from away, so it need not be exact.
fn off_the_arm(p: Vec3) -> f32 {
    p.distance(Vec3::Z * p.z.clamp(0.0, 0.25))
}

impl Tracker {
    /// How fast the hands move towards or past each other now.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn forget(&mut self) {
        *self = Tracker { together: self.together, ..Tracker::default() };
    }

    /// For two controllers that are tapped together.
    pub fn together() -> Tracker {
        Tracker { together: true, ..Tracker::default() }
    }

    /// One frame. Returns every double tap that ends in this frame, the
    /// closest pair of taps last. With a `head`, it is noted where that was.
    pub fn update(&mut self, head: Option<Pose>, other: Option<Pose>, tapping: Option<Pose>, dt: f32) -> Vec<Take> {
        let (Some(other), Some(tapping)) = (other, tapping) else {
            self.forget();
            return Vec::new();
        };
        if dt > STALL {
            self.forget();
        }
        if dt <= 0.0 {
            return Vec::new();
        }
        self.time += dt as f64;
        let face = head.map(|h| h.inverse().then(other));
        let now = Sample { time: self.time, at: other.inverse().then(tapping), room: [tapping.pos, other.pos], face };
        self.recent.push_back(now);
        while self.recent.len() > 2 && self.time - self.recent[1].time >= SPAN {
            self.recent.pop_front();
        }
        while self.landed.front().is_some_and(|l| self.time - l.time > GAP.end as f64 * 1.5) {
            self.landed.pop_front();
        }
        let (Some(a), Some(b)) = (self.recent.front(), self.recent.back()) else { return Vec::new() };
        let took = (b.time - a.time) as f32;
        if took <= 0.0 {
            return Vec::new();
        }
        let v = (b.at.pos - a.at.pos) / took;
        let room = [0, 1].map(|i| b.room[i].distance(a.room[i]) / took);
        self.speed = v.length();
        let Some(s) = &mut self.stroke else {
            if self.speed > MOVING {
                let dir = v / self.speed;
                self.stroke = Some(Stroke { from: a.at.pos, dir, peak: self.speed, peaked: self.time, room });
            }
            return Vec::new();
        };
        if v.dot(s.dir) > s.peak * OVER {
            s.room = [0, 1].map(|i| s.room[i].max(room[i]));
            if self.speed > s.peak {
                (s.peak, s.dir, s.peaked) = (self.speed, v / self.speed, self.time);
            }
            return Vec::new();
        }
        let Some(s) = self.stroke.take() else { return Vec::new() };
        self.land(s)
    }

    /// A move ended. If it was a tap, pairs it with the ones before.
    fn land(&mut self, s: Stroke) -> Vec<Take> {
        // The hand may have bounced already: the tap is where it got furthest.
        let deepest = self.recent.iter().max_by(|a, b| a.at.pos.dot(s.dir).total_cmp(&b.at.pos.dot(s.dir)));
        let Some(end) = deepest else { return Vec::new() };
        let stop = (end.time - s.peaked).max(0.0) as f32;
        let nearer = |far: fn(Vec3) -> f32| far(end.at.pos) < far(s.from) - 0.005;
        let is_tap = s.peak > TAP_SPEED
            && (end.at.pos - s.from).dot(s.dir) > TAP_TRAVEL
            && stop < TAP_STOP
            && (nearer(off_the_arm) || self.together && nearer(Vec3::length))
            && (self.together || s.room[0] > s.room[1]);
        if !is_tap {
            return Vec::new();
        }
        let now = Landed { tap: Tap { at: end.at, speed: s.peak, stop, face: end.face }, time: end.time, from: s.from, dir: s.dir };
        let pair = |l: &Landed| {
            let (gap, a, b) = ((now.time - l.time) as f32, l.tap.at.pos, now.tap.at.pos);
            let lifted = (a - now.from).dot(l.dir) > LIFT;
            (GAP.contains(&gap) && a.distance(b) < APART && lifted).then_some(Take { taps: [l.tap, now.tap], gap })
        };
        let takes = self.landed.iter().filter_map(pair).collect();
        self.landed.push_back(now);
        takes
    }
}

/// How closely a tap has to match the recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Closeness {
    Loose,
    #[default]
    Close,
    Exact,
}

impl Closeness {
    fn room(self) -> f32 {
        match self {
            Closeness::Loose => 1.6,
            Closeness::Close => 1.0,
            Closeness::Exact => 0.7,
        }
    }
}

/// What was different from the recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Miss {
    Place,
    Turned,
    TooFast,
    TooSlow,
    TooClose,
    TooFarApart,
    Soft,
    /// Not held where it was before the eyes.
    Face,
}

/// A middle value and how far from it is still fine.
#[derive(Clone, Copy, Debug)]
struct Band<T> {
    mid: T,
    room: f32,
}

/// `base` allows for what five examples cannot show. The examples themselves
/// always match, however strict.
fn room(off: impl Iterator<Item = f32> + Clone, base: f32, most: f32, c: Closeness) -> f32 {
    let n = off.clone().count().max(1) as f32;
    let spread = (off.clone().map(|o| o * o).sum::<f32>() / n).sqrt();
    let widest = off.fold(0.0, f32::max);
    (c.room() * (base + 2.0 * spread).min(most)).max(widest * 1.1)
}

fn band(values: impl Iterator<Item = f32> + Clone, base: f32, most: f32, c: Closeness) -> Band<f32> {
    let mid = values.clone().sum::<f32>() / values.clone().count().max(1) as f32;
    Band { mid, room: room(values.map(|v| (v - mid).abs()), base, most, c) }
}

/// A place and a turn, with room around both.
struct Around {
    pos: Band<Vec3>,
    rot: Band<Quat>,
}

impl Around {
    /// `pos` and `rot` are what to allow at least and at most.
    fn learn(poses: impl Iterator<Item = Pose> + Clone, pos: (f32, f32), rot: (f32, f32), c: Closeness) -> Option<Around> {
        let near = poses.clone().next()?.rot;
        let mid = poses.clone().map(|p| p.pos).sum::<Vec3>() / poses.clone().count() as f32;
        // Turns are close together here, so their plain average will do.
        let sum = poses.clone().map(|p| p.rot * p.rot.dot(near).signum()).fold(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), |a, b| a + b);
        let turn = if sum.length() > 0.1 { sum.normalize() } else { near };
        Some(Around {
            pos: Band { mid, room: room(poses.clone().map(|p| p.pos.distance(mid)), pos.0, pos.1, c) },
            rot: Band { mid: turn, room: room(poses.map(|p| p.rot.angle_between(turn)), rot.0, rot.1, c) },
        })
    }

    fn placed(&self, p: Pose) -> bool {
        p.pos.distance(self.pos.mid) <= self.pos.room
    }

    fn turned(&self, p: Pose) -> bool {
        p.rot.angle_between(self.rot.mid) <= self.rot.room
    }
}

struct Spot {
    at: Around,
    /// Set if the examples say where the head was.
    face: Option<Around>,
    /// Logarithms, as twice as fast is as different as half as fast.
    speed: Band<f32>,
    stop: Band<f32>,
}

/// What all the examples have in common.
pub struct Pattern {
    spots: [Spot; 2],
    gap: Band<f32>,
}

impl Pattern {
    /// None without examples.
    pub fn learn(takes: &[Take], c: Closeness) -> Option<Pattern> {
        let spot = |i: usize| {
            let taps = takes.iter().map(move |t| t.taps[i]);
            Some(Spot {
                at: Around::learn(taps.clone().map(|t| t.at), (0.02, 0.06), (0.35, 0.8), c)?,
                // Hands find their place at the eyes less exactly.
                face: Around::learn(taps.clone().filter_map(|t| t.face), (0.04, 0.09), (0.35, 0.8), c),
                speed: band(taps.clone().map(|t| t.speed.ln()), 0.3, 0.6, c),
                stop: band(taps.map(|t| t.stop), 0.025, 0.05, c),
            })
        };
        Some(Pattern { spots: [spot(0)?, spot(1)?], gap: band(takes.iter().map(|t| t.gap.ln()), 0.25, 0.5, c) })
    }

    /// The slowest and fastest tap that matches, in metres a second.
    pub fn speeds(&self) -> (f32, f32) {
        let ends = |s: &Spot| ((s.speed.mid - s.speed.room).exp(), (s.speed.mid + s.speed.room).exp());
        let (a, b) = (ends(&self.spots[0]), ends(&self.spots[1]));
        (a.0.min(b.0), a.1.max(b.1))
    }

    /// Meant to be the gesture, though it may not match.
    pub fn is_near(&self, take: &Take) -> bool {
        self.spots.iter().zip(&take.taps).all(|(s, t)| t.at.pos.distance(s.at.pos.mid) < 0.15)
    }

    pub fn check(&self, take: &Take) -> Result<(), Miss> {
        let both = || self.spots.iter().zip(&take.taps);
        if both().any(|(s, t)| !s.at.placed(t.at)) {
            return Err(Miss::Place);
        }
        if both().any(|(s, t)| !s.at.turned(t.at)) {
            return Err(Miss::Turned);
        }
        let held = |s: &Spot, t: &Tap| s.face.as_ref().is_none_or(|f| t.face.is_some_and(|p| f.placed(p) && f.turned(p)));
        if both().any(|(s, t)| !held(s, t)) {
            return Err(Miss::Face);
        }
        for (s, t) in both() {
            match t.speed.ln() - s.speed.mid {
                d if d > s.speed.room => return Err(Miss::TooFast),
                d if d < -s.speed.room => return Err(Miss::TooSlow),
                _ => {}
            }
        }
        match take.gap.ln() - self.gap.mid {
            d if d > self.gap.room => return Err(Miss::TooFarApart),
            d if d < -self.gap.room => return Err(Miss::TooClose),
            _ => {}
        }
        // Stopping even more sharply than in the recording is fine.
        if both().any(|(s, t)| t.stop > s.stop.mid + s.stop.room) {
            return Err(Miss::Soft);
        }
        Ok(())
    }
}

/// Collects the examples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub takes: Vec<Take>,
    /// Which hand taps: 0 is left, 1 is right. Known from the first example.
    pub hand: Option<usize>,
}

impl Recording {
    /// False if it is too unlike the others to be one of them.
    pub fn add(&mut self, hand: usize, take: Take) -> bool {
        let fits = self.hand.is_none_or(|h| h == hand) && self.takes.iter().all(|t| t.resembles(&take));
        // With only one to compare to, either may be the odd one. Go by the
        // latest, or a slip at the start would spoil the rest.
        if !fits && self.takes.len() == 1 {
            self.takes.clear();
        }
        let keep = fits || self.takes.is_empty();
        if keep {
            self.hand = Some(hand);
            self.takes.push(take);
        }
        fits
    }

    pub fn done(&self) -> bool {
        self.takes.len() >= TAKES
    }
}

/// Pretend hands for tests.
#[cfg(test)]
pub mod pretend {
    use super::*;

    /// How a double tap is done.
    #[derive(Clone, Copy, Debug)]
    pub struct Style {
        /// Where the tap lands, seen from the left controller.
        pub spot: Vec3,
        pub turn: f32,
        /// Metres the hand lifts, and seconds each way down and up takes.
        pub lift: f32,
        pub down: f32,
        pub up: f32,
        /// A tap in the air, that slows down by itself.
        pub air: bool,
        /// Which hand taps.
        pub hand: usize,
    }

    pub const USUAL: Style =
        Style { spot: Vec3::new(0.01, 0.07, 0.14), turn: 0.0, lift: 0.07, down: 0.1, up: 0.13, air: false, hand: 1 };

    /// A small generator, so that tests always see the same numbers.
    pub struct Dice(pub u32);
    impl Dice {
        /// Between -1 and 1.
        pub fn roll(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        }
        pub fn vec(&mut self) -> Vec3 {
            Vec3::new(self.roll(), self.roll(), self.roll())
        }
    }

    impl Style {
        /// The same gesture as a person would repeat it.
        pub fn again(self, d: &mut Dice) -> Style {
            Style {
                spot: self.spot + d.vec() * 0.012,
                turn: self.turn + d.roll() * 0.12,
                lift: self.lift * (1.0 + 0.15 * d.roll()),
                down: self.down * (1.0 + 0.12 * d.roll()),
                up: self.up * (1.0 + 0.12 * d.roll()),
                ..self
            }
        }

        /// Height over the spot at a time after the hand set off from rest.
        fn height(&self, t: f32) -> Option<f32> {
            let ease = |x: f32| x * x * (3.0 - 2.0 * x);
            let hold = 0.03;
            // Speeding up until the arm is in the way, or stopping softly.
            let drop = |x: f32| if self.air { 1.0 - ease(x) } else { 1.0 - x.powf(1.7) };
            let parts = [
                (0.5, 0.25, self.lift),   // comes near
                (0.25, self.lift, self.lift),
                (self.down, self.lift, 0.0),
                (hold, 0.0, 0.0),
                (self.up, 0.0, self.lift),
                (self.down, self.lift, 0.0),
                (hold, 0.0, 0.0),
                (0.4, 0.0, 0.25),
                (0.7, 0.25, 0.25),
            ];
            let mut start = 0.0;
            for (long, from, to) in parts {
                if t < start + long {
                    let x = (t - start) / long;
                    return Some(if to == 0.0 && from > 0.0 { from * drop(x) } else { from + (to - from) * ease(x) });
                }
                start += long;
            }
            None
        }

        /// Both controllers in the room, frame by frame, with the time each
        /// frame took. The other arm gives a little and tracking jitters.
        pub fn play(self, fps: f32, d: &mut Dice) -> Vec<(f32, [Pose; 2])> {
            let mut out = Vec::new();
            let mut t = 0.0;
            let up = self.spot.with_z(0.0).normalize();
            let holder_rot = Quat::from_euler(glam::EulerRot::YXZ, -1.1, 0.2, 0.3);
            while let Some(h) = self.height(t) {
                let sway = Vec3::new((t * 1.3).sin(), (t * 1.7).cos(), (t * 0.9).sin()) * 0.01;
                let holder = Pose { pos: Vec3::new(-0.1, 1.2, -0.35) + sway, rot: holder_rot };
                let at = Pose { pos: self.spot + up * h, rot: Quat::from_rotation_y(1.4 + self.turn) };
                let mut tapping = holder.then(at);
                tapping.pos += d.vec() * 0.0005;
                let hands = if self.hand == 1 { [holder, tapping] } else { [tapping, holder] };
                let dt = 1.0 / fps;
                out.push((dt * (1.0 + 0.1 * d.roll()), hands));
                t += dt;
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pretend::*;
    use super::*;

    fn watch(hand: usize, frames: &[(f32, [Pose; 2])]) -> Vec<Take> {
        let mut t = Tracker::default();
        frames.iter().flat_map(|(dt, h)| t.update(None, Some(h[1 - hand]), Some(h[hand]), *dt)).collect()
    }

    fn record(style: Style, fps: f32, d: &mut Dice) -> Recording {
        let mut r = Recording::default();
        while !r.done() {
            let take = watch(style.hand, &style.again(d).play(fps, d));
            assert!(r.add(style.hand, *take.last().expect("a double tap")), "the same tap again");
        }
        r
    }

    fn hits(p: &Pattern, style: Style, fps: f32, d: &mut Dice) -> bool {
        watch(1, &style.play(fps, d)).iter().any(|t| p.check(t).is_ok())
    }

    #[test]
    fn a_double_tap_is_measured_where_and_as_fast_as_it_was() {
        for fps in [72.0, 90.0, 144.0] {
            let takes = watch(1, &USUAL.play(fps, &mut Dice(1)));
            let t = takes.last().expect("found");
            assert!(t.taps.iter().all(|t| t.at.pos.distance(USUAL.spot) < 0.008), "{t:?}");
            assert!((t.gap - 0.26).abs() < 0.03, "{}", t.gap);
            // It hits at 1.7 * lift / down.
            assert!(t.taps.iter().all(|t| (0.8..1.25).contains(&t.speed)), "{t:?}");
        }
    }

    #[test]
    fn the_hand_that_taps_is_told_from_the_one_that_is_tapped() {
        for hand in [0, 1] {
            let frames = Style { hand, ..USUAL }.play(90.0, &mut Dice(2));
            assert!(!watch(hand, &frames).is_empty());
            assert!(watch(1 - hand, &frames).is_empty());
        }
    }

    #[test]
    fn repeating_the_recorded_tap_works_at_any_frame_rate() {
        let mut d = Dice(3);
        let r = record(USUAL, 90.0, &mut d);
        for fps in [72.0, 90.0, 120.0] {
            let p = Pattern::learn(&r.takes, Closeness::Close).unwrap();
            let n = (0..200).filter(|_| hits(&p, USUAL.again(&mut d), fps, &mut d)).count();
            assert!(n >= 190, "{n} of 200 at {fps}");
        }
    }

    #[test]
    fn the_examples_match_however_strict() {
        for seed in 0..20 {
            let r = record(USUAL, 90.0, &mut Dice(seed));
            for c in [Closeness::Loose, Closeness::Close, Closeness::Exact] {
                let p = Pattern::learn(&r.takes, c).unwrap();
                assert!(r.takes.iter().all(|t| p.check(t).is_ok()));
            }
        }
    }

    #[test]
    fn similar_taps_do_not_count() {
        let mut d = Dice(5);
        let r = record(USUAL, 90.0, &mut d);
        let p = Pattern::learn(&r.takes, Closeness::Close).unwrap();
        let others = [
            ("on the back of the hand", Style { spot: Vec3::new(0.01, 0.07, 0.0), ..USUAL }),
            ("up the arm", Style { spot: Vec3::new(0.01, 0.07, 0.25), ..USUAL }),
            ("from the side", Style { spot: Vec3::new(0.09, 0.0, 0.14), ..USUAL }),
            ("half as fast", Style { down: 0.21, up: 0.25, ..USUAL }),
            ("twice as hard", Style { lift: 0.15, ..USUAL }),
            ("with a long wait", Style { up: 0.35, ..USUAL }),
            ("with the hand turned", Style { turn: 1.2, ..USUAL }),
        ];
        for (what, style) in others {
            let n = (0..50).filter(|_| hits(&p, style.again(&mut d), 90.0, &mut d)).count();
            assert_eq!(n, 0, "{what}");
        }
    }

    #[test]
    fn stricter_lets_less_through() {
        let mut d = Dice(6);
        let r = record(USUAL, 90.0, &mut d);
        let off = Style { spot: USUAL.spot + Vec3::Z * 0.04, ..USUAL };
        let n = [Closeness::Loose, Closeness::Close, Closeness::Exact].map(|c| {
            let p = Pattern::learn(&r.takes, c).unwrap();
            (0..100).filter(|_| hits(&p, off.again(&mut d), 90.0, &mut d)).count()
        });
        assert!(n[0] > n[1] && n[1] >= n[2] && n[2] < 10, "{n:?}");
    }

    /// A hand darting about over the other wrist, for a quarter of an hour.
    #[test]
    fn waving_a_hand_over_the_wrist_does_nothing() {
        let mut d = Dice(7);
        let r = record(USUAL, 90.0, &mut d);
        let p = Pattern::learn(&r.takes, Closeness::Close).unwrap();
        let (mut t, mut pairs, mut fired) = (Tracker::default(), 0, 0);
        let mut at = USUAL.spot;
        for _ in 0..4000 {
            let (from, to) = (at, USUAL.spot + Vec3::Y * 0.05 + d.vec() * 0.12);
            let frames = (9.0 + 25.0 * d.roll().abs()).floor();
            for f in 1..=frames as usize {
                let x = f as f32 / frames;
                at = from.lerp(to, x * x * (3.0 - 2.0 * x));
                let hand = Pose { pos: at, rot: Quat::from_rotation_y(1.4) };
                for take in t.update(None, Some(Pose::IDENTITY), Some(hand), 1.0 / 90.0) {
                    pairs += 1;
                    fired += p.check(&take).is_ok() as u32;
                }
            }
        }
        assert!(pairs > 50 && fired == 0, "{fired} of {pairs}");
    }

    #[test]
    fn an_odd_one_out_is_not_kept() {
        let mut d = Dice(8);
        let mut one = |s: Style| *watch(1, &s.again(&mut d).play(90.0, &mut d)).last().unwrap();
        let odd = Style { spot: Vec3::new(0.01, 0.07, 0.0), ..USUAL };
        let mut r = Recording::default();
        assert!(r.add(1, one(odd)));
        assert!(!r.add(1, one(USUAL)));
        assert_eq!(r.takes.len(), 1, "starts over from the latest");
        assert!(r.add(1, one(USUAL)));
        assert!(!r.add(1, one(odd)));
        assert!(!r.add(0, one(USUAL)), "the other hand");
        assert_eq!((r.takes.len(), r.hand), (2, Some(1)));
    }

    #[test]
    fn a_controller_that_drops_out_starts_afresh() {
        let mut frames = USUAL.play(90.0, &mut Dice(9)).into_iter();
        let mut t = Tracker::default();
        // Up to just after the first tap, which ends 0.85 seconds in.
        for (dt, h) in frames.by_ref().take(82) {
            assert!(t.update(None, Some(h[0]), Some(h[1]), dt).is_empty());
        }
        t.update(None, None, None, 0.011);
        assert!(frames.all(|(dt, h)| t.update(None, Some(h[0]), Some(h[1]), dt).is_empty()));
    }
}
