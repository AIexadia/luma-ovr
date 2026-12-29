//! Double taps recorded by the wearer: one behind the wrist that hides
//! everything and brings it back, and one at the eyes that opens the zoom.
//! This is their menus and what they do; `tap` does the recognising.

use crate::place::{Anchor, Placement};
use crate::scope::{in_view, Look, SharedWish, Where, ZOOMS};
use crate::space::Pose;
use crate::tap::{at_eyes, Closeness, Miss, Pattern, Recording, Take, Tracker, TAKES};
use crate::ui::gesture::{self as ui, Act, Tone, View, Zoom};
use crate::widget::{Command, Edge, Pointer, Widget, World};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use tiny_skia::Pixmap;

const HANDS: [&str; 2] = ["left", "right"];
/// Metres a pixel, so that both menus have keys of the same size.
const SCALE: f32 = 0.0005;
const FADE: f32 = 0.16;
/// Seconds after a tap that counted before the next can.
const REST: f32 = 0.8;
/// Seconds without another tap before an example is taken. Coming near the
/// wrist can look like a tap too, and only the last two are the real ones.
const QUIET: f32 = 0.5;
const NOTE: f32 = 6.0;
/// The graph: points, and seconds between them.
const POINTS: usize = 90;
const STEP: f32 = 1.0 / 30.0;
/// Seconds the hands may drop from the eyes before the zoom closes.
const LOWERED: f32 = 0.6;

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

/// The zoom and what it needs to know.
#[derive(Default)]
struct Scope {
    look: Look,
    /// Close when the hands come down.
    lower: bool,
    open: bool,
    /// Both hands are at the eyes.
    held: bool,
    /// Seconds since they last were, or since the hand that carries the window
    /// was last in view.
    down: Option<f32>,
    /// The stick was let go of since. It may still be walking someone about.
    ready: bool,
    wish: SharedWish,
}

impl Scope {
    fn show(&mut self, on: bool) {
        (self.open, self.held, self.down, self.ready) = (on, false, None, false);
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
    /// Set for the tap at the eyes.
    scope: Option<Scope>,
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
            scope: None,
            pattern: Pattern::learn(&settings.takes, settings.closeness),
            settings,
            trackers: Default::default(),
            recording: None,
            pending: None,
            rest: 0.0,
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

    /// The tap at the eyes, which opens the zoom.
    pub fn zoom(saved: &serde_json::Value, wish: SharedWish) -> Gesture {
        let mut g = Gesture::new(saved);
        g.trackers = [Tracker::default(), Tracker::together()];
        // Right to left is as good as left to right here.
        g.settings.hand = 1;
        if !g.settings.takes.iter().all(|t| t.taps.iter().all(|t| t.face.is_some())) {
            g.settings.takes.clear();
            g.pattern = None;
        }
        let get = |k: &str| saved.get(k).cloned().unwrap_or_default();
        let mut look = Look::deserialize(get("look")).unwrap_or_default().checked();
        // How versions before 0.17 kept it.
        if get("look")["above"] == true && get("look")["place"].is_null() {
            look.place = Where::Above;
        }
        g.scope = Some(Scope { look, lower: get("lower").as_bool().unwrap_or(false), wish, ..Scope::default() });
        g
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
        // A hand that holds or presses something is not tapping.
        if world.hands_busy || self.rest > 0.0 {
            self.trackers.iter_mut().for_each(Tracker::forget);
            return;
        }
        let zoom = self.scope.is_some();
        for hand in if zoom { 1..2 } else { 0..2 } {
            let takes = self.trackers[hand].update(zoom.then_some(world.head), hands[1 - hand], hands[hand], world.dt);
            let Some(last) = takes.last() else { continue };
            // Each place has one gesture, so that neither sets off the other.
            if at_eyes(world.head, hands, 0.0) != zoom {
                if self.recording.is_some() {
                    self.feel(Feel::Twice);
                    let words = if zoom { "Hold both controllers up to your eyes" } else { "Too close to your eyes. That spot is for the zoom." };
                    self.say(words, Tone::Bad);
                }
                continue;
            }
            if self.recording.is_some() {
                self.pending = Some((hand, *last, 0.0));
            } else if hand == self.settings.hand {
                self.judge(&takes, world.out);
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
    fn judge(&mut self, takes: &[Take], out: &mut Vec<Command>) {
        let Some(p) = &self.pattern else { return };
        let mut results = takes.iter().map(|t| p.check(t));
        if results.any(|r| r.is_ok()) {
            self.rest = REST;
            if self.open {
                self.say("That's it!", Tone::Good);
                self.feel(Feel::Once);
            }
            if let Some(s) = &mut self.scope {
                if self.open || self.settings.on {
                    s.show(!s.open);
                    self.feel(Feel::Once);
                }
            } else if self.open {
                // Only a try.
            } else if self.settings.on {
                self.feel(Feel::Once);
                out.push(Command::ToggleHideAll);
            }
            return;
        }
        let last = takes.last().filter(|t| self.open && p.is_near(t)).and_then(|t| p.check(t).err());
        if let Some(miss) = last {
            self.say(
                match miss {
                    Miss::Place => "Not quite the same spot",
                    Miss::Turned => "The controllers were turned differently",
                    Miss::TooFast => "Too fast",
                    Miss::TooSlow => "Too gentle",
                    Miss::TooClose => "The two taps were too close together",
                    Miss::TooFarApart => "The two taps were too far apart",
                    Miss::Soft => "It didn't stop as suddenly",
                    Miss::Face => "The controllers were held differently",
                },
                Tone::Bad,
            );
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
            _ => {
                let Some(s) = &mut self.scope else { return };
                match a {
                    Act::Where(place) => s.look.place = place,
                    Act::Own => {
                        let own = s.look.own_mut();
                        *own = !*own;
                    }
                    Act::Steady => s.look.steady = !s.look.steady,
                    Act::Lower => s.lower = !s.lower,
                    Act::Look => return s.show(!s.open),
                    _ => return,
                }
            }
        }
        out.push(Command::Save);
    }

    /// Moves a slider that is held.
    fn slide(&mut self, hand: usize, x: f32, out: &mut Vec<Command>) {
        let Some(s) = &mut self.scope else { return };
        match self.view.pressed[hand] {
            Some(Act::Zoom) => s.look.set_zoom_knob(ui::slide(x)),
            Some(Act::Size) => s.look.set_size_knob(ui::slide(x)),
            _ => return,
        }
        out.push(Command::Save);
    }

    fn update_scope(&mut self, world: &mut World) {
        let hands = HANDS.map(|h| world.device(h).and_then(|d| d.pose));
        let Some(s) = &mut self.scope else { return };
        if s.wish.failed.take() {
            s.show(false);
            self.note = Some(("SteamVR didn't share its picture. Restart it and try again.".into(), Tone::Bad, 0.0));
        }
        let Some(s) = self.scope.as_mut() else { return };
        let was = s.held;
        s.held = s.open && at_eyes(world.head, hands, if was { 0.08 } else { 0.0 });
        let carrier = hands[if s.look.left_hand { 0 } else { 1 }];
        let up = s.held || (s.open && s.look.place == Where::Hand && in_view(world.head, carrier));
        if s.held {
            s.ready |= was && world.sticks.iter().all(|t| t.length() < 0.15);
            let push = world.sticks.map(|t| t.y).into_iter().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
            if s.ready && push.abs() > 0.2 {
                s.look.zoom = (s.look.zoom * (push * 1.1 * world.dt).exp()).clamp(ZOOMS.0, ZOOMS.1);
                world.out.push(Command::Save);
            }
        } else {
            s.ready = false;
        }
        if up {
            s.down = Some(0.0);
        } else {
            if let Some(t) = &mut s.down {
                *t += world.dt;
                if s.open && s.lower && *t > LOWERED {
                    s.show(false);
                }
            }
        }
        s.wish.look.set(s.open.then_some(s.look));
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
            (_, Some(r)) if r.takes.is_empty() && self.scope.is_some() => ("Hold them up, tap twice, then pause".into(), Tone::Plain),
            (_, Some(r)) if r.takes.is_empty() => ("Tap your wrist twice, then pause".into(), Tone::Plain),
            (_, Some(r)) => (format!("{} more, just the same", TAKES - r.takes.len()), Tone::Plain),
            _ if self.scope.as_ref().is_some_and(|s| s.open && s.wish.instead.get()) => ("No game window fits, so it's below for now".into(), Tone::Bad),
            _ if recorded && self.scope.is_some() => ("At your eyes, push a stick up or down to zoom".into(), Tone::Plain),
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
            // Rounded, or the menu is redrawn for changes nobody can see.
            zoom: self.scope.as_ref().map(|s| {
                let look = Look { zoom: (s.look.zoom * 20.0).round() / 20.0, size: s.look.size.round(), ..s.look };
                Zoom { look, lower: s.lower, open: s.open }
            }),
            ..self.view
        };
    }
}

impl Widget for Gesture {
    fn name(&self) -> &'static str {
        if self.scope.is_some() { "zoom" } else { "gesture" }
    }

    fn pixels(&self) -> (u32, u32) {
        ui::pixels(self.scope.is_some())
    }

    fn width(&self) -> f32 {
        self.pixels().0 as f32 * SCALE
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
        ui::is_handle(self.scope.is_some(), self.view.bar.unwrap_or_default(), x, y)
    }

    fn holds_hands(&self) -> bool {
        self.scope.as_ref().is_some_and(|s| s.held)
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
        self.update_scope(world);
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
        let hit = |x, y| ui::hit(self.scope.as_ref().map(|s| s.look.place), x, y);
        match event {
            Pointer::Hover(x, y) => self.view.hover[hand] = hit(x, y),
            Pointer::Held(x, y) => {
                self.view.hover[hand] = hit(x, y);
                self.slide(hand, x, world.out);
            }
            Pointer::Down(x, y) => {
                self.view.hover[hand] = hit(x, y);
                self.view.pressed[hand] = self.view.hover[hand];
                self.slide(hand, x, world.out);
            }
            Pointer::Up(x, y) => {
                if let Some(a) = self.view.pressed[hand].take().filter(|a| Some(*a) == hit(x, y)) {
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
        let mut v = serde_json::to_value(&self.settings).unwrap_or_default();
        if let Some(s) = &self.scope {
            v["look"] = serde_json::to_value(s.look).unwrap_or_default();
            v["lower"] = s.lower.into();
        }
        v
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
        head: Pose,
        stick: f32,
        out: Vec<Command>,
    }

    const STANDING: Pose = Pose { pos: Vec3::new(0.0, 1.6, 0.0), ..Pose::IDENTITY };
    /// Where the head is if the pretend hands are up at the eyes.
    const PEERING: Pose = Pose { pos: Vec3::new(-0.05, 1.2, -0.25), ..Pose::IDENTITY };

    impl Rig {
        fn new(saved: &serde_json::Value) -> Rig {
            Rig { g: Gesture::new(saved), d: Dice(11), busy: false, head: STANDING, stick: 0.0, out: Vec::new() }
        }

        fn zoom(saved: &serde_json::Value) -> Rig {
            Rig { g: Gesture::zoom(saved, SharedWish::default()), head: PEERING, ..Rig::new(saved) }
        }

        fn looking(&self) -> bool {
            self.g.scope.as_ref().unwrap().wish.look.get().is_some()
        }

        fn frame(&mut self, dt: f32, hands: Option<[Pose; 2]>, f: impl FnOnce(&mut Gesture, &mut World)) {
            let device = |i: usize| Device { id: HANDS[i].into(), label: String::new(), pose: hands.map(|h| h[i]), battery: None, charging: false };
            let devices = [device(0), device(1)];
            let mut w = World {
                head: self.head,
                dt,
                devices: &devices,
                theme: Default::default(),
                glide: 0.16,
                hands_busy: self.busy,
                sticks: [glam::Vec2::new(0.0, self.stick); 2],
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
            Rig::new(&serde_json::Value::Null).record(s)
        }

        fn record(self, s: Style) -> Rig {
            let mut r = self;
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
            (Style { lift: 0.16, ..USUAL }, "Too fast"),
            (Style { spot: USUAL.spot + Vec3::Z * 0.09, ..USUAL }, "Not quite the same spot"),
        ] {
            r.tap(s);
            assert_eq!(r.g.view.note.0, words);
        }
    }

    #[test]
    fn a_tap_at_the_eyes_opens_and_closes_the_zoom() {
        for hand in [0, 1] {
            let s = Style { hand, ..USUAL };
            let mut r = Rig::zoom(&serde_json::Value::Null).record(s);
            r.press(Act::Close);
            let saved = r.g.save();
            let mut r = Rig::zoom(&serde_json::from_str(&saved.to_string()).unwrap());
            for n in 0..10 {
                r.tap(s);
                assert_eq!(r.looking(), n % 2 == 0, "try {n} with hand {hand}");
            }
            assert_eq!(r.toggles(), 0);
            // The same tap with the head held elsewhere: lower, turned, away.
            let moved = [
                Pose { pos: PEERING.pos + Vec3::Y * 0.13, ..PEERING },
                Pose { rot: glam::Quat::from_rotation_y(1.2), ..PEERING },
                STANDING,
            ];
            for head in moved {
                r.head = head;
                (0..5).for_each(|_| r.tap(s));
                assert!(!r.looking(), "{head:?}");
            }
        }
    }

    #[test]
    fn a_window_over_a_hand_stays_while_that_hand_is_in_view() {
        let mut r = Rig::zoom(&serde_json::json!({ "look": { "above": true } }));
        let look = |r: &Rig| r.g.scope.as_ref().unwrap().look;
        assert_eq!(look(&r).place, Where::Above, "as an older version kept it");
        r.press(Act::Where(Where::Hand));
        r.press(Act::Lower);
        r.press(Act::Look);
        let run = |r: &mut Rig, hands, n: usize| (0..n).for_each(|_| r.frame(0.011, hands, |g, w| g.tick(w)));
        let at = |v| PEERING.then(Pose { pos: v, ..Pose::IDENTITY });
        let (up, low) = (at(Vec3::new(0.15, -0.2, -0.45)), at(Vec3::new(0.2, -0.7, -0.1)));
        run(&mut r, Some([PEERING; 2]), 20);
        run(&mut r, Some([low, up]), 200);
        assert!(r.looking() && !r.g.holds_hands(), "the game keeps its buttons");
        r.press(Act::Own);
        assert!(look(&r).left_hand && look(&r).frame);
        run(&mut r, Some([low, up]), 100);
        assert!(!r.looking(), "the left hand is down");
        let saved = r.g.save();
        assert_eq!(look(&Rig::zoom(&saved)), look(&r));
    }

    #[test]
    fn neither_tap_sets_off_the_other() {
        let mut wrist = Rig::recorded(USUAL);
        let mut zoom = Rig::zoom(&serde_json::Value::Null).record(USUAL);
        wrist.press(Act::Close);
        zoom.press(Act::Close);
        wrist.toggles();
        // Even with the hands placed just alike, only the head tells them apart.
        (wrist.head, zoom.head) = (PEERING, STANDING);
        (0..10).for_each(|_| wrist.tap(USUAL));
        (0..10).for_each(|_| zoom.tap(USUAL));
        assert_eq!(wrist.toggles(), 0);
        assert!(!zoom.looking());
        // Nor can it be recorded in the wrong place.
        zoom.g.open(Pose::IDENTITY);
        zoom.press(Act::Record);
        zoom.tap(USUAL);
        assert_eq!(zoom.g.recording.as_ref().map(|r| r.takes.len()), Some(0));
        assert_eq!(zoom.g.view.note.0, "Hold both controllers up to your eyes");
    }

    #[test]
    fn sticks_zoom_at_the_eyes_and_lowering_the_hands_can_close_it() {
        let mut r = Rig::zoom(&serde_json::Value::Null);
        let up = Some([PEERING; 2]);
        let zoom = |r: &Rig| r.g.scope.as_ref().unwrap().look.zoom;
        let run = |r: &mut Rig, hands, n: usize| (0..n).for_each(|_| r.frame(0.011, hands, |g, w| g.tick(w)));
        r.stick = 1.0;
        run(&mut r, up, 20);
        assert!(!r.g.holds_hands() && !r.looking());
        r.press(Act::Look);
        run(&mut r, up, 20);
        assert!(r.g.holds_hands() && r.looking());
        assert_eq!(zoom(&r), 3.0, "a stick that walks someone about must be let go of first");
        r.stick = 0.0;
        run(&mut r, up, 2);
        r.stick = 1.0;
        run(&mut r, up, 30);
        assert!(zoom(&r) > 4.0);
        run(&mut r, up, 900);
        assert_eq!(zoom(&r), ZOOMS.1);
        run(&mut r, None, 200);
        assert!(r.looking() && !r.g.holds_hands(), "it stays unless asked not to");
        r.press(Act::Lower);
        run(&mut r, up, 20);
        run(&mut r, None, 20);
        assert!(r.looking(), "a moment is fine");
        run(&mut r, None, 60);
        assert!(!r.looking());
        r.press(Act::Look);
        run(&mut r, None, 200);
        assert!(r.looking(), "opened from the menu, the hands were never up");
        r.g.scope.as_ref().unwrap().wish.failed.set(true);
        run(&mut r, None, 1);
        assert!(!r.looking());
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
