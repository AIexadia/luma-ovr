//! The wrist tap: a double tap behind the wrist, recorded by the wearer, that
//! hides everything and brings it back. This is its menu and what it does;
//! `tap` does the recognising.

use crate::place::{Anchor, Placement};
use crate::space::Pose;
use crate::tap::{Closeness, Miss, Pattern, Recording, Take, Tracker, TAKES};
use crate::ui::gesture::{self as ui, Act, Tone, View};
use crate::widget::{Command, Edge, Pointer, Widget, World};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use tiny_skia::Pixmap;

const HANDS: [&str; 2] = ["left", "right"];
const WIDTH: f32 = 0.42;
const FADE: f32 = 0.16;
/// Seconds after a tap that counted before the next can.
const REST: f32 = 0.8;
/// Seconds without another tap before an example is taken. Coming near the
/// wrist can look like a tap too, and only the last two are the real ones.
const QUIET: f32 = 0.5;
/// The log stays small, however long the app runs.
const MOST_LOGGED: u32 = 300;
const NOTE: f32 = 6.0;
/// The graph: points, and seconds between them.
const POINTS: usize = 90;
const STEP: f32 = 1.0 / 30.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    on: bool,
    closeness: Closeness,
    /// The hand that taps: 0 is left, 1 is right.
    hand: usize,
    takes: Vec<Take>,
    /// Where the drag bar is. None goes by the general setting.
    bar_edge: Option<Edge>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { on: true, closeness: Closeness::default(), hand: 1, takes: Vec::new(), bar_edge: None }
    }
}

/// What the controllers feel like after a tap.
#[derive(Clone, Copy, PartialEq)]
enum Feel {
    Once,
    Twice,
    Long,
}

impl Feel {
    /// None when it is over.
    fn strength(self, age: f32) -> Option<f32> {
        let (on, end) = match self {
            Feel::Once => (true, 0.07),
            Feel::Twice => (!(0.07..0.16).contains(&age), 0.23),
            Feel::Long => (true, 0.3),
        };
        (age < end).then_some(if on { 0.7 } else { 0.0 })
    }
}

pub struct Gesture {
    settings: Settings,
    pattern: Option<Pattern>,
    /// One for each hand that may be the tapping one.
    trackers: [Tracker; 2],
    recording: Option<Recording>,
    /// The latest double tap while recording, whose hand, and its age.
    pending: Option<(usize, Take, f32)>,
    rest: f32,
    /// Lines written to the log so far.
    logged: u32,
    feel: Option<(Feel, f32)>,
    note: Option<(String, Tone, f32)>,
    place: Placement,
    open: bool,
    fade: f32,
    trace: VecDeque<f32>,
    step: f32,
    /// The fastest since the last point of the graph.
    top: f32,
    moved: bool,
    view: View,
    drawn: Option<(View, Pixmap)>,
}

impl Gesture {
    /// `saved` is what `save` returned last time.
    pub fn new(saved: &serde_json::Value) -> Gesture {
        let mut settings = Settings::deserialize(saved).unwrap_or_default();
        settings.hand = settings.hand.min(1);
        if settings.takes.len() != TAKES || !settings.takes.iter().all(Take::is_sane) {
            settings.takes.clear();
        }
        Gesture {
            pattern: Pattern::learn(&settings.takes, settings.closeness),
            settings,
            trackers: Default::default(),
            recording: None,
            pending: None,
            rest: 0.0,
            logged: 0,
            feel: None,
            note: None,
            place: Placement::new(None, Anchor::Room),
            open: false,
            fade: 0.0,
            trace: std::iter::repeat_n(0.0, POINTS).collect(),
            step: 0.0,
            top: 0.0,
            moved: false,
            view: View::default(),
            drawn: None,
        }
    }

    fn say(&mut self, words: impl Into<String>, tone: Tone) {
        self.note = Some((words.into(), tone, 0.0));
    }

    fn feel(&mut self, f: Feel) {
        self.feel = Some((f, 0.0));
    }

    fn learn(&mut self) {
        self.pattern = Pattern::learn(&self.settings.takes, self.settings.closeness);
    }

    fn watch(&mut self, world: &mut World) {
        self.rest = (self.rest - world.dt).max(0.0);
        let hands = HANDS.map(|h| world.device(h).and_then(|d| d.pose));
        if self.rest > 0.0 {
            self.trackers.iter_mut().for_each(Tracker::forget);
            return;
        }
        for hand in 0..2 {
            self.trackers[hand].lenient = self.recording.is_none();
            let takes = self.trackers[hand].update(hands[1 - hand], hands[hand], world.dt);
            let Some(last) = takes.last() else { continue };
            if self.recording.is_some() {
                if world.hands_busy {
                    continue;
                }
                self.pending = Some((hand, *last, 0.0));
            } else if hand == self.settings.hand {
                self.judge(&takes, world.hands_busy, world.out);
            }
        }
        if let Some((hand, take, age)) = &mut self.pending {
            *age += world.dt;
            if *age > QUIET {
                let (hand, take) = (*hand, *take);
                self.pending = None;
                self.keep(hand, take, world.out);
            }
        }
    }

    /// A double tap while not recording: does it match?
    fn judge(&mut self, takes: &[Take], busy: bool, out: &mut Vec<Command>) {
        let Some(p) = &self.pattern else { return };
        let mut results = takes.iter().map(|t| p.check(t));
        if results.any(|r| r.is_ok()) {
            // A hand that holds or presses something is not tapping.
            if busy {
                self.log("matched, but a hand was holding or pressing something", out);
                return;
            }
            self.rest = REST;
            if self.open {
                self.say("That's it!", Tone::Good);
                self.feel(Feel::Once);
            } else if self.settings.on {
                self.feel(Feel::Once);
                self.log("matched", out);
                out.push(Command::ToggleHideAll);
            }
            return;
        }
        let Some(last) = takes.last().filter(|t| p.is_near(t)) else { return };
        let Err(miss) = p.check(last) else { return };
        if self.settings.on {
            let line = format!("missed, {miss:?} with {:?}: {} of what is allowed", self.settings.closeness, p.compare(last));
            self.log(&line, out);
        }
        if self.open {
            self.say(
                match miss {
                    Miss::Place => "Not quite the same spot",
                    Miss::Turned => "The controllers were turned differently",
                    Miss::TooFast => "Too fast",
                    Miss::TooSlow => "Too gentle",
                    Miss::TooClose => "The two taps were too close together",
                    Miss::TooFarApart => "The two taps were too far apart",
                    Miss::Soft => "It didn't stop as suddenly",
                },
                Tone::Bad,
            );
        }
    }

    /// For log.txt, so that it can tell why a tap was not taken.
    fn log(&mut self, what: &str, out: &mut Vec<Command>) {
        if self.logged < MOST_LOGGED {
            self.logged += 1;
            out.push(Command::Log(format!("wrist tap {what}")));
        }
    }

    /// A finished example.
    fn keep(&mut self, hand: usize, take: Take, out: &mut Vec<Command>) {
        let Some(r) = &mut self.recording else { return };
        let had = r.takes.len();
        let fits = r.add(hand, take);
        let left = TAKES - r.takes.len();
        if !fits {
            self.feel(Feel::Twice);
            let words = if had == 1 { "Different from the first. Counting from this one." } else { "That one was different. Do it like before." };
            return self.say(words, Tone::Bad);
        }
        if left > 0 {
            self.feel(Feel::Once);
            return self.say(format!("Got it. {left} more, just the same."), Tone::Good);
        }
        self.settings.hand = hand;
        self.settings.takes = std::mem::take(&mut r.takes);
        self.settings.on = true;
        self.recording = None;
        self.learn();
        self.feel(Feel::Long);
        self.say("Saved. Now try it here.", Tone::Good);
        out.push(Command::Save);
    }

    fn act(&mut self, a: Act, out: &mut Vec<Command>) {
        match a {
            Act::Close => return self.close(),
            Act::Record => {
                self.note = None;
                self.pending = None;
                self.recording = if self.recording.is_some() { None } else { Some(Recording::default()) };
                return;
            }
            Act::Closeness(c) => {
                self.settings.closeness = c;
                self.learn();
            }
            Act::Toggle if self.settings.takes.is_empty() => return self.say("Record your tap first", Tone::Bad),
            Act::PlaceBar(e) => self.settings.bar_edge = e,
            Act::Toggle => self.settings.on = !self.settings.on,
        }
        out.push(Command::Save);
    }

    fn update_trace(&mut self, dt: f32) {
        let hand = self.recording.as_ref().map_or(self.settings.hand, |r| r.hand.unwrap_or(1));
        self.top = self.top.max(self.trackers[hand].speed());
        self.step += dt;
        if self.step >= STEP {
            self.step = (self.step - STEP).min(STEP);
            let gone = self.trace.pop_front();
            // Resting hands draw a flat line, which need not be redrawn.
            let v = std::mem::take(&mut self.top);
            self.trace.push_back(if v < 0.05 { 0.0 } else { v });
            self.moved |= gone.iter().chain(&self.trace).any(|v| *v > 0.0);
        }
    }

    fn update_view(&mut self, world: &World) {
        let both = HANDS.iter().all(|h| world.device(h).is_some_and(|d| d.pose.is_some()));
        let recorded = !self.settings.takes.is_empty();
        let note = match (&self.note, &self.recording) {
            _ if !both => ("Turn on both controllers".into(), Tone::Bad),
            (Some((n, t, _)), _) => (n.clone(), *t),
            (_, Some(r)) if r.takes.is_empty() => ("Tap your wrist twice, then pause".into(), Tone::Plain),
            (_, Some(r)) => (format!("{} more, just the same", TAKES - r.takes.len()), Tone::Plain),
            _ if recorded => ("Try it. Nothing hides while this menu is open.".into(), Tone::Plain),
            _ => (format!("You'll do it {TAKES} times, so it knows your tap"), Tone::Plain),
        };
        self.view = View {
            theme: world.theme,
            bar: world.bars.on(self.settings.bar_edge),
            edge: self.settings.bar_edge,
            recording: self.recording.as_ref().map(|r| r.takes.len()),
            recorded,
            on: self.settings.on && recorded,
            closeness: self.settings.closeness,
            note,
            speeds: self.pattern.as_ref().map(Pattern::speeds),
            ..self.view
        };
    }
}

impl Widget for Gesture {
    fn name(&self) -> &'static str {
        "gesture"
    }

    fn pixels(&self) -> (u32, u32) {
        ui::PIXELS
    }

    fn width(&self) -> f32 {
        WIDTH
    }

    fn pose(&self) -> Option<Pose> {
        self.place.pose().filter(|_| self.fade > 0.0)
    }

    fn opacity(&self) -> f32 {
        self.fade
    }

    fn placement(&mut self) -> Option<&mut Placement> {
        Some(&mut self.place)
    }

    fn is_handle(&self, x: f32, y: f32) -> bool {
        ui::is_handle(self.view.bar.unwrap_or_default(), x, y)
    }

    fn open(&mut self, head: Pose) {
        self.open = true;
        self.place.put(Pose::in_front_of(head, 0.8).offset(Vec3::Y * -0.08));
    }

    fn close(&mut self) {
        self.open = false;
        self.recording = None;
        self.pending = None;
        self.note = None;
    }

    fn is_open(&self) -> bool {
        self.open
    }

    fn tick(&mut self, world: &mut World) {
        self.place.update(world.dt, world.glide, world.find());
        let step = world.dt / FADE;
        self.fade = (self.fade + if self.open { step } else { -step }).clamp(0.0, 1.0);
        if let Some((_, _, age)) = &mut self.note {
            *age += world.dt;
        }
        self.note.take_if(|(_, _, age)| *age > NOTE);
        self.watch(world);
        if let Some((f, age)) = &mut self.feel {
            match f.strength(*age) {
                Some(s) if s > 0.0 => world.out.extend([0, 1].map(|hand| Command::Buzz { hand, strength: s })),
                Some(_) => {}
                None => self.feel = None,
            }
        }
        if let Some((_, age)) = &mut self.feel {
            *age += world.dt;
        }
        if self.open {
            self.update_trace(world.dt);
        }
        self.update_view(world);
    }

    fn pointer(&mut self, hand: usize, event: Pointer, world: &mut World) {
        let hand = hand.min(1);
        match event {
            Pointer::Hover(x, y) | Pointer::Held(x, y) => self.view.hover[hand] = ui::hit(x, y),
            Pointer::Down(x, y) => {
                self.view.hover[hand] = ui::hit(x, y);
                self.view.pressed[hand] = self.view.hover[hand];
            }
            Pointer::Up(x, y) => {
                if let Some(a) = self.view.pressed[hand].take().filter(|a| Some(*a) == ui::hit(x, y)) {
                    self.act(a, world.out);
                }
            }
            Pointer::Scroll(_) => {}
            Pointer::Leave => {
                self.view.hover[hand] = None;
                self.view.pressed[hand] = None;
            }
        }
        self.update_view(world);
    }

    fn redraw(&mut self) -> Option<Pixmap> {
        // Hidden panels cost nothing.
        if self.fade == 0.0 {
            return None;
        }
        let same = self.drawn.as_ref().is_some_and(|(v, _)| *v == self.view);
        let moved = std::mem::take(&mut self.moved);
        if same && !moved {
            return None;
        }
        if !same {
            self.drawn = Some((self.view.clone(), ui::draw(&self.view)));
        }
        let (v, base) = self.drawn.as_ref()?;
        Some(ui::trace(base.clone(), v, self.trace.iter().copied()))
    }

    fn save(&self) -> serde_json::Value {
        serde_json::to_value(&self.settings).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tap::pretend::{Dice, Style, USUAL};
    use crate::widget::{Device, Status};

    struct Rig {
        g: Gesture,
        d: Dice,
        busy: bool,
        out: Vec<Command>,
    }

    impl Rig {
        fn new(saved: &serde_json::Value) -> Rig {
            Rig { g: Gesture::new(saved), d: Dice(11), busy: false, out: Vec::new() }
        }

        fn frame(&mut self, dt: f32, hands: Option<[Pose; 2]>, f: impl FnOnce(&mut Gesture, &mut World)) {
            let device = |i: usize| Device { id: HANDS[i].into(), label: String::new(), pose: hands.map(|h| h[i]), battery: None, charging: false, sings: false };
            let devices = [device(0), device(1)];
            let mut w = World {
                head: Pose { pos: Vec3::Y * 1.6, ..Pose::IDENTITY },
                dt,
                devices: &devices,
                theme: Default::default(),
                glide: 0.16,
                hands_busy: self.busy,
                beside: false,
                status: Status::default(),
                bars: Default::default(),
                out: &mut self.out,
            };
            f(&mut self.g, &mut w);
        }

        fn tap(&mut self, s: Style) {
            for (dt, hands) in s.again(&mut self.d).play(90.0, &mut self.d) {
                self.frame(dt, Some(hands), |g, w| g.tick(w));
            }
        }

        fn press(&mut self, a: Act) {
            self.frame(0.011, None, |g, w| g.act(a, w.out));
        }

        fn toggles(&mut self) -> usize {
            std::mem::take(&mut self.out).iter().filter(|c| **c == Command::ToggleHideAll).count()
        }

        fn recorded(s: Style) -> Rig {
            let mut r = Rig::new(&serde_json::Value::Null);
            r.g.open(Pose::IDENTITY);
            r.press(Act::Record);
            for n in 0..TAKES {
                assert_eq!(r.g.recording.as_ref().map(|r| r.takes.len()), Some(n));
                r.tap(s);
            }
            assert!(r.g.recording.is_none() && r.out.contains(&Command::Save));
            r
        }
    }

    #[test]
    fn nothing_happens_before_it_is_recorded() {
        let mut r = Rig::new(&serde_json::Value::Null);
        (0..5).for_each(|_| r.tap(USUAL));
        assert_eq!(r.toggles(), 0);
    }

    #[test]
    fn a_recorded_tap_toggles_once_each_time_the_menu_is_closed() {
        for hand in [0, 1] {
            let s = Style { hand, ..USUAL };
            let mut r = Rig::recorded(s);
            r.tap(s);
            assert_eq!(r.toggles(), 0, "only a try while the menu is open");
            assert_eq!(r.g.view.note.0, "That's it!");
            r.press(Act::Close);
            for _ in 0..10 {
                r.tap(s);
                assert_eq!(r.toggles(), 1);
            }
            r.tap(Style { hand: 1 - hand, ..USUAL });
            assert_eq!(r.toggles(), 0, "the other way around is another gesture");
            r.busy = true;
            r.tap(s);
            assert!(r.out.iter().any(|c| matches!(c, Command::Log(l) if l.contains("holding"))));
            assert_eq!(r.toggles(), 0, "not while a hand holds something");
        }
    }

    #[test]
    fn the_recording_and_choices_survive_a_restart() {
        let mut r = Rig::recorded(USUAL);
        r.press(Act::Closeness(Closeness::Loose));
        let saved = r.g.save();
        let mut again = Rig::new(&serde_json::from_str(&saved.to_string()).unwrap());
        assert_eq!(again.g.settings, r.g.settings);
        again.tap(USUAL);
        assert_eq!(again.toggles(), 1);
        again.press(Act::Toggle);
        again.tap(USUAL);
        assert_eq!(again.toggles(), 0, "switched off");
        // A damaged file loses the recording, not the app.
        let mut bad = saved.clone();
        bad["takes"][0]["taps"][0]["speed"] = serde_json::json!(-1.0);
        assert!(Gesture::new(&bad).pattern.is_none());
        assert!(Gesture::new(&serde_json::json!({ "takes": 3 })).pattern.is_none());
    }

    #[test]
    fn recording_again_can_be_called_off() {
        let mut r = Rig::recorded(USUAL);
        let was = r.g.settings.clone();
        r.press(Act::Record);
        r.tap(Style { lift: 0.12, ..USUAL });
        r.press(Act::Record);
        assert_eq!(r.g.settings, was);
        r.press(Act::Close);
        r.toggles();
        r.tap(USUAL);
        assert_eq!(r.toggles(), 1);
    }

    #[test]
    fn a_try_says_what_was_different() {
        let mut r = Rig::recorded(USUAL);
        for (s, words) in [
            (Style { lift: 0.24, ..USUAL }, "Too fast"),
            (Style { spot: USUAL.spot + Vec3::Z * 0.12, ..USUAL }, "Not quite the same spot"),
        ] {
            r.tap(s);
            assert_eq!(r.g.view.note.0, words);
        }
    }

    #[test]
    fn the_log_says_why_a_tap_was_missed() {
        let mut r = Rig::recorded(USUAL);
        r.press(Act::Close);
        r.out.clear();
        r.tap(Style { spot: USUAL.spot + Vec3::Z * 0.12, ..USUAL });
        let lines: Vec<_> = r.out.iter().filter_map(|c| if let Command::Log(l) = c { Some(l.as_str()) } else { None }).collect();
        assert!(lines.iter().any(|l| l.starts_with("wrist tap missed, Place with Close: place")), "{lines:?}");
        assert_eq!(r.toggles(), 0);
    }

    #[test]
    fn a_menu_at_rest_is_not_redrawn() {
        let mut r = Rig::recorded(USUAL);
        assert!(r.g.redraw().is_some());
        let still = Some([Pose::IDENTITY; 2]);
        for _ in 0..900 {
            r.frame(0.011, still, |g, w| g.tick(w));
        }
        r.g.redraw();
        r.frame(0.011, still, |g, w| g.tick(w));
        assert!(r.g.redraw().is_none());
    }
}
