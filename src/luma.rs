//! Lumas: windows that live as stars on the wrist menu and, once pressed, hang
//! in the middle of the view. This is how they move: how they follow the view,
//! make room for each other and turn into light and back.

use crate::space::Pose;
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// How far before the eyes open Lumas hang.
pub const AWAY: f32 = 1.25;
/// How far a hand may shift or turn one that it holds before it goes home.
pub const TUG: f32 = 0.13;
/// The least and the most people can set for that.
pub const TUGS: (f32, f32) = (0.05, 1.0);
pub const TWIST: f32 = 25.0;
/// Degrees between neighbours, across and up. The latter leaves room for a bar.
const GAP: Vec2 = Vec2::new(2.5, 6.0);
/// The most a group may fill of the view, in degrees.
const MOST: Vec2 = Vec2::new(88.0, 64.0);
/// How much further than its leeway the view may go for each degree of window,
/// as people turn to look at the edges.
const EDGES: f32 = 0.45;

/// How much of a show becoming a star and opening again is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Show {
    /// Things only fade.
    None,
    Subtle,
    #[default]
    Normal,
    Full,
}

impl Show {
    pub const ALL: [Show; 4] = [Show::None, Show::Subtle, Show::Normal, Show::Full];

    pub fn name(self) -> &'static str {
        match self {
            Show::None => "None",
            Show::Subtle => "Subtle",
            Show::Normal => "Normal",
            Show::Full => "Full",
        }
    }

    pub fn plan(self) -> Plan {
        let plan = |motes, pop, travel, open, flare, spread| Plan { motes, pop, travel, open, flare, spread };
        match self {
            Show::None => plan(0, 0.16, 0.0, 0.16, 0.0, 0.0),
            Show::Subtle => plan(14, 0.24, 0.55, 0.32, 0.0, 0.05),
            Show::Normal => plan(64, 0.3, 0.8, 0.46, 0.7, 0.16),
            Show::Full => plan(150, 0.4, 1.05, 0.62, 1.0, 0.34),
        }
    }
}

/// One of those in numbers. Times are in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Sparks that fly.
    pub motes: usize,
    /// Until the window has burst.
    pub pop: f32,
    /// How long the sparks are under way.
    pub travel: f32,
    /// How long opening takes.
    pub open: f32,
    /// How bright the burst is, 0 to 1.
    pub flare: f32,
    /// How far sparks are thrown, in metres.
    pub spread: f32,
}

impl Plan {
    /// When the sparks leave.
    fn launch(&self) -> f32 {
        self.pop * 0.55
    }

    /// When they have become a star.
    pub fn arrives(&self) -> f32 {
        if self.motes == 0 { self.pop } else { self.launch() + self.travel }
    }

    /// A window that bursts: how wide it is, compared to before, and how solid.
    pub fn burst(&self, t: f32) -> (f32, f32) {
        let k = (t / self.pop).clamp(0.0, 1.0);
        if self.motes == 0 {
            return (1.0, 1.0 - k);
        }
        let swell = 0.07 * self.flare * (k / 0.35 * PI / 2.0).min(PI / 2.0).sin();
        let gone = ((k - 0.35) / 0.65).max(0.0);
        ((1.0 + swell) * (1.0 - 0.98 * gone * gone), 1.0 - ((k - 0.7) / 0.3).max(0.0))
    }

    /// The flash as it bursts: how wide, compared to the window, how bright, and
    /// how far it has turned.
    pub fn flash(&self, t: f32) -> Option<(f32, f32, f32)> {
        let k = (t - self.pop * 0.4) / (self.pop * 1.7);
        let bright = self.flare * (k * 6.0).min(1.0) * (1.0 - k).max(0.0).powf(1.6);
        (self.flare > 0.0 && k > 0.0 && k < 1.0).then_some((0.35 + 1.05 * (1.0 - (1.0 - k).powi(3)), bright, k * 0.5))
    }

    /// How far a window that opens has come, 0 to 1 and a little past on the way.
    pub fn opened(&self, t: f32) -> f32 {
        let k = (t / self.open).clamp(0.0, 1.0) - 1.0;
        let over = 1.1 * self.flare;
        1.0 + (1.0 + over) * k * k * k + over * k * k
    }
}

/// How closely open Lumas follow the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Leeway {
    Closely,
    #[default]
    Normal,
    Loosely,
}

impl Leeway {
    pub const ALL: [Leeway; 3] = [Leeway::Closely, Leeway::Normal, Leeway::Loosely];

    pub fn name(self) -> &'static str {
        match self {
            Leeway::Closely => "Closely",
            Leeway::Normal => "Normal",
            Leeway::Loosely => "Loosely",
        }
    }

    /// Degrees across and up, metres, and roughly how many seconds behind.
    fn slack(self) -> (Vec2, f32, f32) {
        match self {
            Leeway::Closely => (Vec2::new(8.0, 7.0), 0.12, 0.26),
            Leeway::Normal => (Vec2::new(16.0, 13.0), 0.2, 0.38),
            Leeway::Loosely => (Vec2::new(28.0, 22.0), 0.35, 0.55),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Top,
    Right,
}

impl Side {
    pub const ALL: [Side; 3] = [Side::Left, Side::Top, Side::Right];

    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "Left",
            Side::Top => "Top",
            Side::Right => "Right",
        }
    }
}

/// What people can set about all of them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lumas {
    pub show: Show,
    pub leeway: Leeway,
    /// Where the stars sit around the wrist menu. None is the side away from
    /// the arm. The panel of windows keeps to the other one.
    pub side: Option<Side>,
    /// Metres that a grabbed one can be moved before it goes home.
    pub tug: f32,
}

impl Default for Lumas {
    fn default() -> Lumas {
        Lumas { show: Show::default(), leeway: Leeway::default(), side: None, tug: TUG }
    }
}

impl Lumas {
    pub fn checked(self) -> Lumas {
        Lumas { tug: if self.tug.is_finite() { self.tug.clamp(TUGS.0, TUGS.1) } else { TUG }, ..self }
    }

    /// Where the slider for `tug` sits, 0 to 1. Short ways get more of it.
    pub fn tug_knob(&self) -> f32 {
        (self.tug / TUGS.0).log(TUGS.1 / TUGS.0).clamp(0.0, 1.0)
    }

    pub fn set_tug_knob(&mut self, t: f32) {
        let tug = TUGS.0 * (TUGS.1 / TUGS.0).powf(t.clamp(0.0, 1.0));
        // Easy to get back to where it started.
        self.tug = if (tug / TUG - 1.0).abs() < 0.06 { TUG } else { tug };
    }

    /// How far one can be turned before it goes home, in degrees.
    pub fn twist(&self) -> f32 {
        TWIST * (self.tug / TUG).max(1.0)
    }
}

/// Follows something without ever overshooting or starting with a jolt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spring(Vec3);

impl Spring {
    fn step(&mut self, at: Vec3, goal: Vec3, lag: f32, dt: f32) -> Vec3 {
        let pace = 2.0 / lag.max(0.01);
        let off = at - goal;
        let push = (self.0 + off * pace) * dt;
        let fade = (-pace * dt).exp();
        self.0 = (self.0 - push * pace) * fade;
        goal + (off + push) * fade
    }
}

/// Where the view was when open Lumas last had to come along. They hang around
/// it, all together. It stays put while the view wanders within the leeway,
/// then glides until it is where the person looks again.
#[derive(Clone, Copy, Debug)]
pub struct Gaze {
    pos: Vec3,
    ahead: Vec3,
    up: Vec3,
    goal: (Vec3, Vec3, Vec3),
    going: bool,
    drift: (Spring, Spring),
}

/// Which way is up for someone. For those who lie down it is along their head.
fn up(head: Pose) -> Vec3 {
    let up = head.rot * Vec3::Y;
    if up.y > 0.6 { Vec3::Y } else { up }
}

impl Gaze {
    pub fn at(head: Pose) -> Gaze {
        let (pos, ahead, up) = (head.pos, head.rot * Vec3::NEG_Z, up(head));
        Gaze { pos, ahead, up, goal: (pos, ahead, up), going: false, drift: Default::default() }
    }

    /// Goes to the middle of the view next, however near it already is.
    pub fn call(&mut self) {
        self.going = true;
    }

    /// The view that Lumas are arranged for.
    pub fn pose(&self) -> Pose {
        let z = -self.ahead;
        let x = self.up.cross(z).normalize_or(z.any_orthonormal_vector());
        Pose { pos: self.pos, rot: Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)).normalize() }
    }

    /// One frame. `half` is how far the group reaches from its middle, in
    /// degrees. While `hold`, it only finishes what it began.
    pub fn follow(&mut self, head: Pose, leeway: Leeway, half: Vec2, hold: bool, dt: f32) {
        let (turn, metres, lag) = leeway.slack();
        let look = head.rot * Vec3::NEG_Z;
        if !hold {
            let seen = self.pose().rot.inverse() * look;
            let off = Vec2::new(seen.x.atan2(-seen.z), seen.y.clamp(-1.0, 1.0).asin()) * 180.0 / PI;
            let past = (off.abs() - (turn + half * EDGES)).max_element() > 0.0;
            let leaned = (self.up.angle_between(up(head))).to_degrees() > 40.0;
            self.going |= past || leaned || self.pos.distance(head.pos) > metres;
            if self.going {
                self.goal = (head.pos, look, up(head));
                // Near enough. The rest it goes by itself, so that a trembling
                // head does not keep it moving.
                self.going = self.ahead.angle_between(look).to_degrees() > 2.0 || self.pos.distance(head.pos) > 0.04;
            }
        }
        let (pos, ahead, up) = self.goal;
        self.pos = self.drift.0.step(self.pos, pos, lag, dt);
        // The way round, for someone who turned about.
        let wide = self.ahead.angle_between(ahead);
        let ahead = if wide > 1.4 {
            let around = Vec3::Y.dot(self.ahead.cross(ahead)).signum();
            let axis = if self.ahead.cross(ahead).length() > 0.1 { self.ahead.cross(ahead).normalize() } else { Vec3::Y * around };
            Quat::from_axis_angle(axis, 1.4) * self.ahead
        } else {
            ahead
        };
        self.ahead = self.drift.1.step(self.ahead, ahead, lag, dt).normalize_or(ahead);
        self.up = self.up.lerp(up, 1.0 - (-dt / lag).exp()).normalize_or(up);
    }
}

/// A place in the group: degrees to the right and up from its middle, and how
/// large, compared to what was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub turn: Vec2,
    pub scale: f32,
    /// Metres from the eyes.
    pub away: f32,
}

impl Slot {
    /// Right ahead.
    pub const MIDDLE: Slot = Slot { turn: Vec2::ZERO, scale: 1.0, away: AWAY };

    pub fn pose(self, view: Pose) -> Pose {
        let rot = Quat::from_rotation_y(-self.turn.x.to_radians()) * Quat::from_rotation_x(self.turn.y.to_radians());
        view.then(Pose { pos: rot * Vec3::NEG_Z * self.away, rot })
    }
}

/// Moves towards a new place when others come and go.
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    at: Vec3,
    away: f32,
    drift: (Spring, Spring),
}

impl Seat {
    pub fn new(s: Slot) -> Seat {
        Seat { at: s.turn.extend(s.scale), away: s.away, drift: Default::default() }
    }

    pub fn go(&mut self, to: Slot, dt: f32) {
        self.at = self.drift.0.step(self.at, to.turn.extend(to.scale), 0.32, dt);
        self.away = self.drift.1.step(Vec3::X * self.away, Vec3::X * to.away, 0.32, dt).x;
    }

    pub fn slot(&self) -> Slot {
        Slot { turn: self.at.truncate(), scale: self.at.z, away: self.away }
    }
}

/// How far away a window of this size hangs, in metres. Bigger ones are further
/// off, but still look bigger.
pub fn away(size: Vec2) -> f32 {
    (AWAY * (size.x.max(size.y * 1.4) / 0.8).powf(0.6)).clamp(0.75, 4.0)
}

/// Finds a place for each window of these sizes, in metres, and says how far
/// the group reaches from its middle. They stand in a row, or in several if
/// there are too many, and shrink only if that is not enough either.
pub fn arrange(sizes: &[Vec2]) -> (Vec<Slot>, Vec2) {
    let angles: Vec<Vec2> = sizes.iter().map(|s| (*s / 2.0 / away(*s)).map(f32::atan) * 360.0 / PI).collect();
    let n = angles.len();
    let rows = |r: usize| -> Vec<&[Vec2]> {
        let mut rest = &angles[..];
        (0..r).map(|i| rest.split_off(..rest.len().div_ceil(r - i)).unwrap_or_default()).collect()
    };
    let wide = |row: &[Vec2]| row.iter().map(|a| a.x).sum::<f32>() + GAP.x * (row.len().max(1) - 1) as f32;
    let tall = |row: &[Vec2]| row.iter().map(|a| a.y).fold(0.0, f32::max);
    let size = |rows: &[&[Vec2]]| Vec2::new(rows.iter().map(|r| wide(r)).fold(0.0, f32::max), rows.iter().map(|r| tall(r)).sum::<f32>() + GAP.y * (rows.len().max(1) - 1) as f32);
    let shrink = |rows: &[&[Vec2]]| if n < 2 { 1.0 } else { (MOST / size(rows)).min_element().min(1.0) };
    // The fewest rows that leave things as large as they can be.
    let best = (1..=n.clamp(1, 4)).map(|r| (r, shrink(&rows(r)))).fold((1, 0.0), |a, b| if b.1 > a.1 + 0.02 { b } else { a });
    let (rows, scale) = (rows(best.0), best.1);
    let all = size(&rows) * scale;
    let mut slots = Vec::new();
    let mut far = sizes.iter().map(|s| away(*s));
    let mut top = all.y / 2.0;
    for row in rows {
        let mut left = -wide(row) * scale / 2.0;
        let mid = top - tall(row) * scale / 2.0;
        for a in row {
            slots.push(Slot { turn: Vec2::new(left + a.x * scale / 2.0, mid), scale, away: far.next().unwrap_or(AWAY) });
            left += (a.x + GAP.x) * scale;
        }
        top -= (tall(row) + GAP.y) * scale;
    }
    (slots, all / 2.0)
}

/// Where a newly opened one goes in the row, to be in the middle.
pub fn middle(open: usize) -> usize {
    open.div_ceil(2)
}

/// How far in the notches of the star are.
pub const NOTCH: f32 = 0.6;

/// A point on the outline of a star with a radius of 1, `t` of the way round
/// from its top.
pub fn outline(t: f32) -> Vec2 {
    let corner = |i: usize| {
        let r = if i % 2 == 0 { 1.0 } else { NOTCH };
        Vec2::from_angle(PI / 2.0 - i as f32 * PI / 5.0) * r
    };
    let along = t.rem_euclid(1.0) * 10.0;
    corner(along as usize).lerp(corner(along as usize + 1), along.fract())
}

/// One end of a flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub pose: Pose,
    /// Of the window, or twice the star's radius.
    pub size: Vec2,
}

#[derive(Clone, Copy, Debug)]
struct Mote {
    /// On the window, from -0.5 to 0.5, and on the star.
    window: Vec2,
    star: Vec2,
    /// Which way it is thrown, up to 1.
    thrown: Vec3,
    /// Which way it bends on the way there.
    bend: Vec3,
    /// When it leaves and how long it needs, as parts of the whole.
    late: f32,
    /// In metres.
    size: f32,
    spark: bool,
}

/// Sparks on their way from a window to its star, or back.
pub struct Flight {
    plan: Plan,
    /// To the star, not from it.
    pub home: bool,
    motes: Vec<Mote>,
    pub time: f32,
}

/// A spark as it is seen: where, how large in metres, and how bright.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark {
    pub at: Vec3,
    pub size: f32,
    pub bright: f32,
    /// It has rays.
    pub star: bool,
}

fn soft(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Flight {
    pub fn new(plan: Plan, home: bool, seed: u64) -> Flight {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut dice = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        // Fewer sparks are enough for opening, where the window itself flies.
        let n = if home { plan.motes } else { plan.motes / 2 };
        let motes = (0..n).map(|i| {
            let around = Vec2::from_angle(dice() * TAU);
            let window = Vec2::new(dice() - 0.5, dice() - 0.5);
            let edge = window / (window.abs().max_element() * 2.0).max(1e-3);
            Mote {
                window: if home { window } else { edge },
                star: outline((i as f32 + 0.5) / n as f32),
                thrown: (around * dice().sqrt() + window).extend(0.3 + 0.7 * dice()),
                bend: Vec3::new(dice() - 0.5, dice() - 0.2, dice() - 0.5),
                late: 0.35 * dice(),
                size: 0.011 + 0.024 * dice() * dice(),
                spark: dice() > 0.6,
            }
        });
        Flight { plan, home, motes: motes.collect(), time: 0.0 }
    }

    /// When the last of it has gone out.
    pub fn over(&self) -> bool {
        let travel = if self.home { self.plan.arrives() } else { self.plan.open + 0.2 };
        self.time > travel + 0.25
    }

    pub fn sparks(&self, window: End, star: End) -> impl Iterator<Item = Spark> + '_ {
        let (wait, travel) = if self.home { (self.plan.launch(), self.plan.travel) } else { (0.0, self.plan.open + 0.2) };
        let along = (self.time - wait) / travel;
        self.motes.iter().filter_map(move |m| {
            // All have arrived once the star is there.
            let t = (along - m.late) / (0.96 - m.late);
            if t <= 0.0 {
                return None;
            }
            let on_window = window.pose.offset((m.window * window.size).extend(0.01));
            let on_star = star.pose.offset((m.star * star.size / 2.0).extend(0.002));
            let (from, to) = if self.home { (on_window.pos, on_star.pos) } else { (on_star.pos, on_window.pos) };
            let k = soft(t.powf(1.25));
            let throw = if self.home { window.pose.rot * m.thrown * self.plan.spread * (1.0 - (1.0 - t.min(1.0)).powi(4)) } else { Vec3::ZERO };
            let bend = m.bend * from.distance(to) * 0.35 * (PI * t.min(1.0)).sin();
            let at = (from + throw).lerp(to, k) + bend * (1.0 - k * 0.5);
            // As fine as the star at that end, or it would be a blot.
            let fine = star.size.x * 0.09;
            let near = if self.home { k } else { 1.0 - k };
            let size = m.size + (fine.min(m.size) - m.size) * near;
            let out = 1.0 - (along - 1.0).max(0.0) * travel / 0.22;
            let end = if self.home { 1.0 } else { 1.0 - soft((t - 0.7) / 0.3) };
            let bright = (t * 9.0).min(1.0) * out.clamp(0.0, 1.0) * end;
            (bright > 0.01).then_some(Spark { at, size, bright, star: m.spark })
        })
    }
}

/// Sparks as a flat picture that faces the head: where that is, how large, and
/// each spark on it, from 0 to 1 across and down, with its size and brightness.
pub struct Cloud {
    pub pose: Pose,
    pub size: Vec2,
    pub sparks: Vec<(Vec2, Vec2, f32, bool)>,
}

impl Cloud {
    /// None without sparks before the head.
    pub fn seen(head: Pose, sparks: &[Spark]) -> Option<Cloud> {
        let mid = sparks.iter().map(|s| s.at).sum::<Vec3>() / sparks.len().max(1) as f32;
        let z = (head.pos - mid).normalize_or_zero();
        let far = (head.pos - mid).length();
        if sparks.is_empty() || far < 0.05 {
            return None;
        }
        let x = (head.rot * Vec3::Y).cross(z).normalize_or(head.rot * Vec3::X);
        let rot = Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z)).normalize();
        let back = rot.inverse();
        // Each where a line from the eyes through it meets the picture.
        let flat: Vec<_> = sparks
            .iter()
            .filter_map(|s| {
                let p = back * (s.at - head.pos);
                let k = far / -p.z;
                (p.z < -0.05 && k < 8.0).then(|| (p.truncate() * k, s.size * k, s.bright, s.star))
            })
            .collect();
        let reach = |f: fn(Vec2, Vec2) -> Vec2, sign: f32| flat.iter().map(|s| s.0 + Vec2::splat(s.1 * sign)).reduce(f);
        let (low, high) = (reach(Vec2::min, -1.0)?, reach(Vec2::max, 1.0)?);
        // Never so small that it is a grain, nor wider than one can see.
        let size = (high - low).clamp(Vec2::splat(0.02), Vec2::splat(6.0));
        let pose = Pose { pos: head.pos + rot * ((low + high) / 2.0).extend(-far), rot };
        let sparks = flat.into_iter().map(|(p, r, bright, star)| {
            let uv = (p - (low + high) / 2.0) / size;
            (Vec2::new(0.5 + uv.x, 0.5 - uv.y), Vec2::splat(r) / size, bright, star)
        });
        Some(Cloud { pose, size, sparks: sparks.collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;
    const HALF: Vec2 = Vec2::new(20.0, 12.0);

    fn head(yaw: f32, pitch: f32) -> Pose {
        let rot = Quat::from_rotation_y(-yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
        Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot }
    }

    fn off(g: &Gaze, h: Pose) -> f32 {
        g.pose().rot.angle_between(h.rot).to_degrees()
    }

    #[test]
    fn it_stays_put_within_the_leeway_and_then_comes_all_the_way() {
        for leeway in Leeway::ALL {
            let mut g = Gaze::at(head(0.0, 0.0));
            let slack = leeway.slack().0 + HALF * EDGES;
            for i in 0..900 {
                let t = i as f32 * DT;
                g.follow(head(slack.x * 0.95 * (3.0 * t).sin(), slack.y * 0.95 * (2.3 * t).cos()), leeway, HALF, false, DT);
            }
            assert!(off(&g, head(0.0, 0.0)) < 1e-2, "{leeway:?} {}", off(&g, head(0.0, 0.0)));
            let there = head(slack.x + 5.0, -8.0);
            (0..400).for_each(|_| g.follow(there, leeway, HALF, false, DT));
            assert!(off(&g, there) < 0.1, "{leeway:?} {}", off(&g, there));
            // Then it lies still again.
            let was = g.pose();
            (0..90).for_each(|i| g.follow(head(slack.x + 5.0 + (i as f32).sin(), -8.0), leeway, HALF, false, DT));
            assert!(g.pose().rot.angle_between(was.rot).to_degrees() < 0.05);
        }
    }

    #[test]
    fn it_never_jolts_even_for_someone_who_turns_about() {
        for to in [40.0, 175.0, -120.0] {
            let mut g = Gaze::at(head(0.0, 0.0));
            let (mut last, mut speed) = (g.pose(), 0.0f32);
            for i in 0..450 {
                g.follow(head(to * (i as f32 * DT / 0.4).min(1.0), 0.0), Leeway::Normal, HALF, false, DT);
                let now = g.pose();
                let next = now.rot.angle_between(last.rot).to_degrees() / DT;
                assert!((next - speed).abs() < 60.0, "{to}: {speed} to {next} degrees a second at frame {i}");
                assert!((now.rot * Vec3::X).y.abs() < 1e-3, "stays level");
                (last, speed) = (now, next);
            }
            assert!(off(&g, head(to, 0.0)) < 0.5, "{to}");
        }
    }

    #[test]
    fn someone_lying_down_sees_it_upright() {
        let mut g = Gaze::at(head(0.0, 0.0));
        let bed = Pose { rot: Quat::from_rotation_z(1.4), ..head(0.0, 0.0) };
        (0..500).for_each(|_| g.follow(bed, Leeway::Normal, HALF, false, DT));
        assert!(off(&g, bed) < 1.0);
    }

    #[test]
    fn nothing_moves_while_it_is_held() {
        let mut g = Gaze::at(head(0.0, 0.0));
        (0..90).for_each(|_| g.follow(head(80.0, 0.0), Leeway::Closely, HALF, true, DT));
        assert_eq!(off(&g, head(0.0, 0.0)), 0.0);
    }

    #[test]
    fn groups_fit_the_view_and_never_overlap() {
        let shapes = [Vec2::new(1.0, 0.56), Vec2::new(0.5, 0.9), Vec2::new(1.3, 0.5), Vec2::new(0.7, 0.7)];
        for n in 1..=8 {
            let sizes: Vec<Vec2> = (0..n).map(|i| shapes[i % 4]).collect();
            let (slots, half) = arrange(&sizes);
            assert_eq!(slots.len(), n);
            assert!(n == 1 || half.x * 2.0 <= MOST.x + 0.1 && half.y * 2.0 <= MOST.y + 0.1, "{n}: {half}");
            let boxes: Vec<(Vec2, Vec2)> = slots.iter().zip(&sizes).map(|(s, m)| (s.turn, (*m / 2.0 / away(*m)).map(f32::atan) * 180.0 / PI * s.scale)).collect();
            for (i, a) in boxes.iter().enumerate() {
                assert!((a.0.abs() + a.1).cmple(half + 0.1).all(), "{n}: {a:?} in {half}");
                for b in &boxes[i + 1..] {
                    assert!(((a.0 - b.0).abs() - a.1 - b.1).max_element() > 1.0, "{n}: {a:?} and {b:?}");
                }
            }
        }
        let one = arrange(&[shapes[0]]).0[0];
        assert_eq!((one.turn, one.scale), (Vec2::ZERO, 1.0));
        let (small, big) = (Vec2::new(0.4, 0.25), Vec2::new(2.0, 1.1));
        assert!(away(small) < 0.9 && away(big) > 1.9);
        assert!(small.x / away(small) < big.x / away(big), "a bigger one still looks bigger");
        assert_eq!(arrange(&shapes[..2]).0[0].scale, 1.0, "two stand side by side as they are");
        assert_eq!([0, 1, 2, 3, 4].map(middle), [0, 1, 1, 2, 2]);
    }

    #[test]
    fn sparks_leave_the_window_and_end_up_as_a_star() {
        let window = End { pose: Pose { pos: Vec3::new(0.0, 1.6, -1.25), rot: Quat::IDENTITY }, size: Vec2::new(1.0, 0.56) };
        let star = End { pose: Pose { pos: Vec3::new(-0.1, 1.2, -0.3), rot: Quat::from_rotation_x(-0.8) }, size: Vec2::splat(0.03) };
        for show in [Show::Subtle, Show::Normal, Show::Full] {
            let plan = show.plan();
            let mut f = Flight::new(plan, true, 7);
            f.time = plan.launch() + 0.02;
            let near = |f: &Flight, e: End, d: f32| f.sparks(window, star).filter(|s| s.at.distance(e.pose.pos) < d).count();
            assert!(f.sparks(window, star).count() == near(&f, window, 1.0));
            f.time = plan.arrives();
            assert_eq!(near(&f, star, 0.017), plan.motes, "{show:?}");
            assert!(f.sparks(window, star).all(|s| s.at.is_finite() && s.at.distance(star.pose.pos) > 0.007));
            let all: Vec<_> = f.sparks(window, star).collect();
            let c = Cloud::seen(head(0.0, 0.0), &all).unwrap();
            assert!(c.size.x < 0.06 && c.sparks.iter().all(|s| s.0.cmpge(Vec2::ZERO).all() && s.0.cmple(Vec2::ONE).all()));
            f.time = plan.arrives() + 0.3;
            assert!(f.over() && f.sparks(window, star).count() == 0);
        }
        assert!(Flight::new(Show::None.plan(), true, 1).motes.is_empty());
        assert!(Cloud::seen(head(0.0, 0.0), &[]).is_none());
    }

    #[test]
    fn windows_open_all_the_way_and_burst_to_nothing() {
        for show in Show::ALL {
            let p = show.plan();
            assert!(p.opened(0.0).abs() < 1e-5 && (p.opened(9.0) - 1.0).abs() < 1e-5);
            assert_eq!(p.burst(0.0), (1.0, 1.0));
            assert!(p.burst(9.0).1 < 1e-5 && p.flash(9.0).is_none());
        }
        assert!(Show::Full.plan().flash(0.3).is_some() && (0..100).all(|i| Show::Subtle.plan().flash(i as f32 * 0.01).is_none()));
    }
}
