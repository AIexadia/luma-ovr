//! Runs the whole app with a pretend headset, controllers and PC.

use glam::{Mat3, Quat, Vec2, Vec3};
use std::collections::HashMap;
use tiny_skia::Pixmap;
use luma_ovr::click::Click;
use luma_ovr::config::{Config, ScreenConfig, Source};
use luma_ovr::place::{Anchor, Placement};
use luma_ovr::space::Pose;
use luma_ovr::stage::*;
use luma_ovr::luma::{Leeway, Show, Side};
use luma_ovr::ui::dock::{self, Page, Press};
use luma_ovr::ui::star::Icon;
use luma_ovr::ui::{Action, Dashboard, Panel, Picker, Settings, Stays, Toolbar, View};
use luma_ovr::gesture::Gesture;
use luma_ovr::keyboard::Keyboard as RealKeyboard;
use luma_ovr::space::{hit_curved, Ray};
use luma_ovr::widget::*;
use luma_ovr::wrist::{Clock, Wrist};

const DT: f32 = 1.0 / 90.0;
const SCREEN: Layer = Layer::Screen(1);

#[derive(Default)]
struct Pc {
    sources: Vec<Source>,
    /// Screens with no picture.
    closed: Vec<u64>,
    did: Vec<String>,
    at: Option<(u64, Vec2)>,
    /// How far apart two fingers were, frame by frame.
    fingers: Vec<Option<f32>>,
    /// What is dragged can go to other windows.
    carries: bool,
    clicks: Vec<Click>,
    /// Screens that take no drops, and why.
    shut: HashMap<u64, Landing>,
    icons: HashMap<String, Icon>,
}

impl Desktop for Pc {
    fn aspect(&self, screen: u64) -> Option<f32> {
        (!self.closed.contains(&screen)).then_some(0.5625)
    }
    fn choices(&mut self) -> Vec<(Source, String)> {
        self.sources.iter().map(|s| (s.clone(), String::new())).collect()
    }
    fn point(&mut self, screen: u64, uv: Vec2) {
        self.at = Some((screen, uv));
    }
    fn button(&mut self, screen: u64, b: Button, down: bool) {
        self.did.push(format!("{b:?} {} {screen}", if down { "down" } else { "up" }));
    }
    fn carries(&mut self) -> bool {
        self.carries
    }
    fn carry_to(&mut self, screen: u64, uv: Vec2) -> Landing {
        self.at = Some((screen, uv));
        if self.did.last().is_none_or(|d| *d != format!("over {screen}")) {
            self.did.push(format!("over {screen}"));
        }
        self.shut.get(&screen).copied().unwrap_or(Landing::Ready)
    }
    fn put_back(&mut self, screen: u64, _: Vec2) {
        self.did.push(format!("back to {screen}"));
    }
    fn carried_picture(&mut self) -> Option<Pixmap> {
        Some(luma_ovr::ui::app_icon(&Default::default()))
    }
    fn name(&self, _: u64) -> Option<String> {
        None
    }
    fn icon(&mut self, source: &Source) -> Option<Icon> {
        self.icons.get(&source.title()).cloned()
    }
    fn focus(&mut self, screen: u64) {
        self.did.push(format!("focus {screen}"));
    }
    fn unfocus(&mut self, next: Option<u64>) {
        self.did.push(format!("unfocus {next:?}"));
    }
    fn wheel(&mut self, screen: u64, amount: i32, sideways: bool) {
        self.did.push(format!("wheel {screen} {} {sideways}", amount.signum()));
    }
    fn pinch(&mut self, screen: u64, fingers: Option<[Vec2; 2]>) {
        self.fingers.push(fingers.map(|f| f[0].distance(f[1])));
        if fingers.is_none() {
            self.did.push(format!("pinch {screen}"));
        }
    }
    fn char(&mut self, c: char, _: Mods) {
        self.did.push(format!("type {c}"));
    }
    fn key(&mut self, k: Key, _: Mods) {
        self.did.push(format!("key {k:?}"));
    }
    fn shortcut(&mut self, key: u16, _: Mods) {
        self.did.push(format!("shortcut {key}"));
    }
    fn note(&mut self, _: usize, note: luma_ovr::melody::Note) {
        assert!(note.hz > 0.0 && note.seconds > 0.0 && note.strength > 0.0 && note.strength <= 1.0);
    }
    fn buzz(&mut self, _: usize, strength: f32) {
        assert!(strength > 0.0 && strength <= 1.0);
    }
    fn click(&mut self, click: Click) {
        self.clicks.push(click);
    }
    fn take_picture(&mut self) {
        self.did.push("picture".into());
    }
    fn paste_to_game(&mut self) {
        self.did.push("paste".into());
    }
    fn paste_news(&self) -> luma_ovr::paste::News {
        Default::default()
    }
    fn log(&mut self, _: &str) {}
    fn start_with_steamvr(&mut self, on: bool) -> Result<(), String> {
        self.did.push(format!("autostart {on}"));
        Ok(())
    }
}

/// A tiny keyboard with a handle on its left half and one key on its right.
struct Keyboard {
    at: Placement,
    open: bool,
    events: std::rc::Rc<std::cell::RefCell<Vec<Pointer>>>,
}

impl Widget for Keyboard {
    fn name(&self) -> &'static str {
        "keyboard"
    }
    fn pixels(&self) -> (u32, u32) {
        (400, 200)
    }
    fn width(&self) -> f32 {
        0.5
    }
    fn pose(&self) -> Option<Pose> {
        self.at.pose().filter(|_| self.open)
    }
    fn placement(&mut self) -> Option<&mut Placement> {
        Some(&mut self.at)
    }
    fn is_handle(&self, x: f32, _: f32) -> bool {
        x < 200.0
    }
    fn open(&mut self, head: Pose) {
        self.open = true;
        self.at.put(Pose::in_front_of(head, 0.6));
    }
    fn close(&mut self) {
        self.open = false;
    }
    fn is_open(&self) -> bool {
        self.open
    }
    fn tick(&mut self, w: &mut World) {
        let find = w.find();
        self.at.update(w.dt, w.glide, find);
    }
    fn pointer(&mut self, _: usize, e: Pointer, w: &mut World) {
        self.events.borrow_mut().push(e);
        if let Pointer::Down(..) = e {
            w.out.push(Command::Char { c: 'a', mods: Mods::default() });
        }
    }
    fn redraw(&mut self) -> Option<Pixmap> {
        None
    }
}

struct Sim {
    stage: Stage,
    pc: Pc,
    head: Option<Pose>,
    hands: [HandInput; 2],
    devices: Vec<Device>,
    dashboard: bool,
    tab: Vec<Tab>,
    events: std::rc::Rc<std::cell::RefCell<Vec<Pointer>>>,
    framing: bool,
    pictures: HashMap<Layer, Pixmap>,
}

fn head() -> Pose {
    Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot: Quat::IDENTITY }
}

fn window(title: &str) -> Source {
    Source::Window { exe: "app.exe".into(), class: "App".into(), title: title.into() }
}

fn device(id: &str, at: Vec3) -> Device {
    let pose = Some(Pose { pos: at, rot: Quat::IDENTITY });
    Device { id: id.into(), label: id.into(), pose, battery: None, charging: false, sings: false }
}

impl Sim {
    fn with(config: Config) -> Sim {
        let events = std::rc::Rc::default();
        let keyboard = Keyboard { at: Placement::new(None, Anchor::Room), open: false, events: std::rc::Rc::clone(&events) };
        Sim { events, ..Sim::wearing(config, vec![Box::new(keyboard)]) }
    }

    /// With the real keyboard, wrist menu and wrist tap.
    fn complete(config: Config) -> Sim {
        let clock = || Clock { hour: 21, minute: 41, hours24: true, month: 12, day: 26, weekday: 6 };
        let wrist = Wrist::new(&Default::default(), Default::default(), clock);
        Sim::wearing(config, vec![Box::new(RealKeyboard::new(&Default::default())), Box::new(wrist), Box::new(Gesture::new(&Default::default()))])
    }

    fn wearing(config: Config, widgets: Vec<Box<dyn Widget>>) -> Sim {
        let mut s = Sim {
            stage: Stage::new(config, widgets, false),
            pc: Pc { sources: vec![Source::Monitor(0), Source::Monitor(1), window("Notes")], ..Pc::default() },
            head: Some(head()),
            hands: Default::default(),
            devices: vec![device("left", Vec3::new(-0.2, 1.2, -0.3)), device("right", Vec3::new(0.2, 1.2, -0.3))],
            dashboard: false,
            tab: Vec::new(),
            events: Default::default(),
            framing: false,
            pictures: HashMap::new(),
        };
        s.run(30);
        s
    }

    fn new() -> Sim {
        Sim::with(Config::default())
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            let frame = Frame {
                dt: DT,
                head: self.head,
                hands: self.hands,
                devices: self.devices.clone(),
                dashboard_open: self.dashboard,
                framing: self.framing,
                tab: std::mem::take(&mut self.tab),
            };
            self.stage.tick(frame, &mut self.pc);
            self.pictures.extend(self.stage.pictures());
        }
    }

    fn layer(&self, l: Layer) -> Option<Shown> {
        self.stage.layers().into_iter().find(|s| s.layer == l)
    }

    fn pose(&self, l: Layer) -> Pose {
        self.layer(l).unwrap_or_else(|| panic!("{l:?} is not shown")).pose
    }

    /// Turns a hand towards a point in the room.
    fn aim(&mut self, hand: usize, at: Vec3) {
        let pos = Vec3::new(if hand == 0 { -0.2 } else { 0.2 }, 1.3, -0.1);
        let rot = Quat::from_rotation_arc(Vec3::NEG_Z, (at - pos).normalize());
        self.hands[hand].aim = Some(Pose { pos, rot });
    }

    /// Points a hand at a spot on a flat layer and lets things settle.
    fn aim_at(&mut self, hand: usize, l: Layer, uv: Vec2, aspect: f32) {
        // Twice, as pointing at a screen can bring out its controls.
        for _ in 0..2 {
            let s = self.layer(l).unwrap_or_else(|| panic!("{l:?} is not shown"));
            let at = Vec3::new((uv.x - 0.5) * s.width, (0.5 - uv.y) * s.width * aspect, 0.0);
            self.aim(hand, s.pose.offset(at).pos);
            self.run(20);
        }
    }

    fn click(&mut self, hand: usize) {
        self.hands[hand].click = true;
        self.run(3);
        self.hands[hand].click = false;
        self.run(3);
    }

    fn view(&self) -> View {
        // Enough of the real one for finding buttons.
        let screens = self.stage.config().screens;
        let stays = screens.first().map(|s| Stays::from(&s.anchor)).unwrap_or_default();
        let choice = |s: &Source| luma_ovr::ui::Choice { title: s.title(), detail: String::new(), monitor: false, used: false };
        View { choices: self.pc.sources.iter().map(choice).collect(), stays, screen: ScreenConfig { bar_edge: screens.first().and_then(|s| s.bar_edge), ..Default::default() }, bars: self.stage.settings().bars(), ..View::default() }
    }

    fn press_on<P: Panel>(&mut self, hand: usize, l: Layer, p: P, a: Action) {
        let r = p.targets(&self.view()).into_iter().find(|t| t.0 == a).unwrap_or_else(|| panic!("no {a:?}")).1;
        let (w, h) = (P::SIZE.0 as f32, P::SIZE.1 as f32);
        self.aim_at(hand, l, Vec2::new((r.x + r.w / 2.0) / w, (r.y + r.h / 2.0) / h), h / w);
        self.click(hand);
    }

    fn toolbar(&mut self, a: Action) {
        if self.layer(Layer::Toolbar).is_none() {
            self.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
        }
        self.press_on(1, Layer::Toolbar, Toolbar, a);
    }

    fn settings(&mut self, a: Action) {
        self.press_on(1, Layer::Settings, Settings, a);
    }

    fn dashboard(&mut self, a: Action) {
        let r = Dashboard.targets(&self.view()).into_iter().find(|t| t.0 == a).unwrap().1;
        let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        self.dashboard = true;
        self.tab = vec![Tab::Move(at), Tab::Down(at), Tab::Up];
        self.run(2);
        self.dashboard = false;
        self.run(30);
    }

    fn put_down(&mut self) {
        self.hands = Default::default();
        self.run(30);
    }
}

fn two() -> Config {
    Config { screens: vec![ScreenConfig::default(), ScreenConfig { source: Source::Monitor(1), ..Default::default() }], ..Config::default() }
}

#[test]
fn starts_with_one_screen_ahead_and_clicks_where_it_points() {
    let mut s = Sim::new();
    assert!(s.pose(SCREEN).pos.distance(Vec3::new(0.0, 1.75, -1.4)) < 1e-3);
    assert_eq!(s.stage.wants_buttons(), [false, false]);
    s.aim(1, s.pose(SCREEN).pos);
    s.run(10);
    assert_eq!(s.stage.wants_buttons(), [false, true]);
    let (id, uv) = s.pc.at.unwrap();
    assert!(id == 1 && uv.distance(Vec2::splat(0.5)) < 1e-3, "{uv}");
    s.click(1);
    s.hands[1].right = true;
    s.run(2);
    s.hands[1].right = false;
    s.hands[1].stick.y = 1.0;
    s.run(4);
    assert_eq!(s.pc.did[..4], ["Left down 1", "Left up 1", "Right down 1", "Right up 1"]);
    assert_eq!(s.pc.did[4], "wheel 1 1 false");
}

#[test]
fn a_trigger_already_down_in_the_game_does_nothing() {
    let mut s = Sim::new();
    s.hands[1].click = true;
    s.aim(1, s.pose(SCREEN).pos);
    s.run(30);
    assert!(s.pc.did.is_empty());
}

#[test]
fn losing_the_headset_or_opening_steamvr_lets_go_of_the_mouse() {
    for lose_head in [true, false] {
        let mut s = Sim::new();
        s.aim(1, s.pose(SCREEN).pos);
        s.run(10);
        s.hands[1].click = true;
        s.run(3);
        s.head = (!lose_head).then_some(head());
        s.dashboard = !lose_head;
        s.run(1);
        assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
        assert_eq!(s.stage.wants_buttons(), [false, false]);
        assert!(s.layer(Layer::Beam(1)).is_none());
    }
}

#[test]
fn a_firm_squeeze_anywhere_carries_the_screen_softly() {
    let mut s = Sim::new();
    let start = s.pose(SCREEN).pos;
    s.aim(1, start + Vec3::new(0.3, 0.2, 0.0));
    s.run(10);
    s.hands[1].squeeze = 0.5;
    s.run(5);
    s.aim(1, start + Vec3::new(0.6, 0.2, 0.0));
    s.run(20);
    assert_eq!(s.pose(SCREEN).pos, start, "a light grip must not grab");
    s.hands[1].squeeze = 0.9;
    s.run(2);
    s.aim(1, start + Vec3::new(-0.4, 0.2, 0.0));
    s.run(1);
    let first = s.pose(SCREEN).pos.distance(start);
    s.run(120);
    let all = s.pose(SCREEN).pos.distance(start);
    assert!(all > 0.7 && first < all * 0.2, "{first} of {all}");
    s.hands[1].squeeze = 0.0;
    s.run(5);
    assert!((s.stage.config().screens[0].place.unwrap().pos - s.pose(SCREEN).pos).length() < 0.01);
}

/// A hand held out to one side, pointing at a spot in the room.
fn reach(x: f32, at: Vec3) -> Option<Pose> {
    let pos = Vec3::new(x, 1.3, -0.1);
    Some(Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - pos).normalize()) })
}

#[test]
fn both_hands_stretch_a_screen() {
    let mut s = Sim::new();
    let (start, width) = (s.pose(SCREEN), s.layer(SCREEN).unwrap().width);
    let spots = [-0.3, 0.3].map(|x| start.pos + Vec3::X * x);
    let hold = |s: &mut Sim, x: [f32; 2], frames| {
        (0..2).for_each(|i| s.hands[i].aim = reach(x[i], spots[i]));
        s.run(frames);
    };
    hold(&mut s, [-0.15, 0.15], 10);
    s.hands[1].squeeze = 0.9;
    s.run(5);
    s.hands[0].squeeze = 0.9;
    s.run(5);
    assert!((s.layer(SCREEN).unwrap().width - width).abs() < 1e-3, "holding still changes nothing");
    hold(&mut s, [-0.225, 0.225], 120);
    assert!((s.layer(SCREEN).unwrap().width / width - 1.5).abs() < 0.02);
    assert!(s.pose(SCREEN).pos.distance(start.pos) < 0.01, "it grows where it is");
    hold(&mut s, [-0.1, 0.2], 120);
    assert!((s.layer(SCREEN).unwrap().width / width - 1.0).abs() < 0.02);
    assert!((s.pose(SCREEN).pos.x - start.pos.x - 0.05).abs() < 0.01, "and moves along with both hands");
    // One hand lets go, the other keeps it without a jump.
    let was = s.pose(SCREEN).pos;
    s.hands[1].squeeze = 0.0;
    s.run(60);
    assert!(s.pose(SCREEN).pos.distance(was) < 0.01);
    s.hands[0].aim.as_mut().unwrap().pos.y += 0.2;
    s.run(120);
    assert!((s.pose(SCREEN).pos.y - was.y - 0.2).abs() < 0.01);
    s.hands[0].squeeze = 0.0;
    s.run(60);
    assert!(s.pc.did.is_empty() && s.stage.config().screens[0].place.is_some());
}

#[test]
fn both_triggers_pinch_what_is_on_the_screen() {
    let mut s = Sim::new();
    let middle = s.pose(SCREEN).pos;
    let hold = |s: &mut Sim, apart: f32, frames| {
        (0..2).for_each(|i| s.hands[i].aim = reach([-0.2, 0.2][i], middle + Vec3::X * apart * [-0.5, 0.5][i]));
        s.run(frames);
    };
    hold(&mut s, 0.2, 10);
    s.hands[1].click = true;
    s.run(8);
    s.hands[0].click = true;
    s.run(5);
    hold(&mut s, 0.6, 60);
    let (first, last) = (s.pc.fingers[0].unwrap(), s.pc.fingers.last().unwrap().unwrap());
    assert!((last / first - 3.0).abs() < 0.05, "{first} to {last}");
    s.hands[1].click = false;
    s.run(5);
    s.hands[0].click = false;
    s.run(5);
    assert_eq!(s.pc.did, ["pinch 1"], "no clicks along the way");
    assert_eq!(s.pc.fingers.iter().filter(|f| f.is_none()).count(), 1);
    assert!((s.pose(SCREEN).pos - middle).length() < 1e-3);

    // One trigger still clicks and drags while the other hand looks on.
    s.pc.did.clear();
    s.hands[1].click = true;
    s.run(3);
    s.hands[1].click = false;
    s.run(3);
    assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
    s.hands[1].click = true;
    s.run(30);
    assert_eq!(s.pc.did[2..], ["Left down 1"]);
    // Opening the dashboard lifts whatever is down.
    s.hands[1].click = false;
    s.run(5);
    s.hands[0].click = true;
    s.hands[1].click = true;
    s.run(5);
    s.pc.did.clear();
    s.dashboard = true;
    s.run(2);
    assert_eq!(s.pc.did, ["pinch 1"]);
}

/// Two screens side by side with a gap, and the right hand dragging something
/// from the left one, seen from the head. The left one is number 1.
fn dragging(carries: bool) -> Sim {
    let mut c = two();
    for (s, x) in c.screens.iter_mut().zip([-0.7, 0.7]) {
        s.place = Some(Pose { pos: Vec3::new(x, 1.6, -1.6), rot: Quat::IDENTITY });
        s.width = 1.0;
    }
    let mut s = Sim::with(c);
    s.pc.carries = carries;
    s.aim(1, Vec3::new(-0.7, 1.6, -1.6));
    s.run(20);
    s.hands[1].click = true;
    s.run(3);
    s.aim(1, Vec3::new(-0.5, 1.6, -1.6));
    s.run(5);
    assert_eq!(s.pc.did, ["Left down 1"]);
    s
}

const OVER_2: Vec3 = Vec3::new(0.6, 1.7, -1.6);
const GAP: Vec3 = Vec3::new(0.0, 1.6, -1.6);

#[test]
fn something_carried_goes_from_one_screen_to_another() {
    let mut s = dragging(true);
    s.aim(1, GAP);
    s.run(10);
    assert!(s.layer(Layer::Carried).is_some() && s.layer(Layer::Landing).is_none());
    s.aim(1, OVER_2);
    s.run(20);
    let (id, uv) = s.pc.at.unwrap();
    assert!(id == 2 && uv.distance(Vec2::new(0.4, 0.5 - 0.1 / 0.5625)) < 5e-3, "{uv}");
    let (frame, screen) = (s.layer(Layer::Landing).unwrap(), s.layer(Layer::Screen(2)).unwrap());
    assert!(frame.sort > screen.sort && frame.width > screen.width);
    assert!(s.layer(Layer::Carried).unwrap().sort < s.layer(Layer::Dot(1)).unwrap().sort);
    s.hands[1].click = false;
    s.run(40);
    assert_eq!(s.pc.did, ["Left down 1", "over 2", "Left up 2"]);
    assert!(s.layer(Layer::Carried).is_none() && s.layer(Layer::Landing).is_none());
    // And everything works as before.
    s.click(1);
    assert_eq!(s.pc.did[3..], ["Left down 2", "Left up 2"]);
}

#[test]
fn a_quick_throw_still_gives_the_window_time_to_notice() {
    for (name, edge) in [("left", Edge::Left), ("top", Edge::Top)] {
        let screen = ScreenConfig { curve: 0.2, bar_edge: Some(edge), ..Default::default() };
        let mut s = Sim::complete(Config { screens: vec![screen], ..Config::default() });
        s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
        s.aim_at(1, Layer::Grip, Vec2::splat(0.5), s.aspect(Layer::Grip));
        s.photograph(&format!("room-bar-{name}"), head(), (1000, 800), 2.4);
    }
    let mut s = dragging(true);
    s.aim(1, OVER_2);
    s.run(1);
    s.hands[1].click = false;
    // The hand is already elsewhere when it lands.
    s.run(1);
    s.aim(1, GAP);
    s.run(8);
    assert_eq!(s.pc.did, ["Left down 1", "over 2"]);
    s.run(20);
    assert_eq!(s.pc.did, ["Left down 1", "over 2", "Left up 2"]);
}

#[test]
fn letting_go_over_nothing_puts_it_back() {
    let mut s = dragging(true);
    s.aim(1, OVER_2);
    s.run(20);
    s.aim(1, GAP);
    s.run(10);
    assert_eq!(s.pc.did, ["Left down 1", "over 2"], "a gap is crossed without a detour");
    s.run(30);
    assert_eq!(s.pc.did.last().unwrap(), "over 1");
    s.hands[1].click = false;
    s.run(30);
    assert_eq!(s.pc.did[1..], ["over 2", "over 1", "back to 1"]);
}

#[test]
fn drags_that_carry_nothing_stay_on_their_screen() {
    let mut s = dragging(false);
    s.aim(1, OVER_2);
    s.run(30);
    let (id, uv) = s.pc.at.unwrap();
    assert!(id == 1 && uv.x > 1.0);
    assert!(s.layer(Layer::Carried).is_none());
    s.hands[1].click = false;
    s.run(5);
    assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
}

#[test]
fn nothing_is_dropped_where_it_cannot_land_or_when_the_hands_are_taken() {
    for shut in [Landing::Refused, Landing::Blocked] {
        let mut s = dragging(true);
        s.pc.shut.insert(2, shut);
        s.aim(1, OVER_2);
        s.run(20);
        s.hands[1].click = false;
        s.run(80);
        assert_eq!(s.pc.did[1..], ["over 2", "back to 1"], "{shut:?}");
    }
    for how in 0..4 {
        let mut s = dragging(true);
        s.aim(1, OVER_2);
        s.run(20);
        match how {
            0 => s.head = None,
            1 => s.dashboard = true,
            2 => s.hands[1].aim = None,
            _ => s.pc.closed.push(1),
        }
        s.run(3);
        assert_eq!(s.pc.did[1..], ["over 2", "back to 1"], "{how}");
        assert!(s.stage.hands_free());
    }
}

#[test]
fn a_locked_screen_stays_put_until_unlocked() {
    let mut s = Sim::new();
    let start = s.pose(SCREEN).pos;
    let grab = |s: &mut Sim| {
        s.aim(1, start);
        s.run(10);
        s.hands[1].grab = true;
        s.run(2);
        s.aim(1, start + Vec3::X * 0.5);
        s.run(60);
        s.hands[1].grab = false;
        s.run(60);
    };
    s.toolbar(Action::ToggleLock);
    grab(&mut s);
    assert_eq!(s.pose(SCREEN).pos, start);
    s.toolbar(Action::ToggleLock);
    grab(&mut s);
    assert!(s.pose(SCREEN).pos.distance(start) > 0.3);
}

#[test]
fn the_toolbar_leaves_when_not_needed_and_comes_back() {
    let mut s = Sim::new();
    s.aim(1, s.pose(SCREEN).pos);
    s.run(30);
    assert!(s.layer(Layer::Toolbar).is_some());
    s.put_down();
    assert!(s.layer(Layer::Toolbar).is_some(), "not at once");
    s.run(150);
    assert!(s.layer(Layer::Toolbar).is_none());
}

#[test]
fn a_hidden_toolbar_only_comes_out_when_pointed_at() {
    let mut s = Sim::new();
    s.toolbar(Action::ToggleSettings);
    s.run(30);
    let bar = s.pose(Layer::Toolbar);
    s.settings(Action::ToggleHideBar);
    assert!(s.stage.config().screens[0].hide_bar);
    assert!(s.layer(Layer::Toolbar).is_some(), "it stays while its settings are open");
    s.settings(Action::ToggleSettings);
    s.aim_at(1, SCREEN, Vec2::new(0.4, 0.4), 0.5625);
    s.run(200);
    assert!(s.layer(Layer::Toolbar).is_none(), "using the screen does not bring it out");
    assert!(s.pc.at.is_some());
    // Passing by does not either.
    s.aim(1, bar.pos);
    s.run(10);
    assert!(s.layer(Layer::Toolbar).is_none());
    assert!(!s.stage.wants_buttons()[1], "nothing there takes the trigger yet");
    s.run(60);
    assert!(s.layer(Layer::Toolbar).is_some_and(|l| l.alpha == 1.0));
    s.run(200);
    s.toolbar(Action::ToggleLock);
    assert!(s.stage.config().screens[0].locked);
    s.put_down();
    s.run(200);
    assert!(s.layer(Layer::Toolbar).is_none());
}

#[test]
fn passthrough_leaves_the_buttons_to_the_game_as_well() {
    let mut s = Sim::new();
    s.toolbar(Action::ToggleSettings);
    s.run(30);
    s.settings(Action::TogglePassthrough);
    assert!(s.stage.wants_buttons()[1], "its menu keeps the trigger to itself");
    s.settings(Action::ToggleSettings);
    s.aim_at(1, SCREEN, Vec2::new(0.3, 0.3), 0.5625);
    assert_eq!((s.stage.reads_buttons(), s.stage.wants_buttons()), ([false, true], [false; 2]));
    s.pc.did.clear();
    s.click(1);
    assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
    // A press that began there stays with the game until it ends.
    s.hands[1].click = true;
    s.run(3);
    s.aim(1, s.pose(Layer::Toolbar).pos);
    s.run(3);
    assert!(!s.stage.wants_buttons()[1]);
    s.hands[1].click = false;
    s.run(3);
    assert!(s.stage.wants_buttons()[1]);
}

#[test]
fn a_screen_that_blocks_input_is_released_by_two_hands() {
    let aspect = 176.0 / 640.0;
    for (curve, width) in [(0.0, 1.6), (0.3, 1.0), (0.11, 0.5), (0.3, 6.0)] {
        let place = Some(Pose { pos: Vec3::new(0.0, 1.6, -1.4 - width / 4.0), rot: Quat::IDENTITY });
        let mut s = Sim::with(Config { screens: vec![ScreenConfig { curve, width, place, passthrough: true, block_input: true, ..Default::default() }], ..Config::default() });
        s.aim(1, s.pose(SCREEN).offset(Vec3::Y * width * 0.2).pos);
        s.run(30);
        s.click(1);
        s.hands[1].stick.y = 1.0;
        s.hands[1].grab = true;
        s.run(20);
        s.hands[1] = HandInput { aim: s.hands[1].aim, ..Default::default() };
        s.run(20);
        assert!(s.pc.did.is_empty() && s.pc.at.is_none(), "{:?}", s.pc.did);
        assert_eq!(s.stage.reads_buttons(), [false; 2]);
        for l in [Layer::Toolbar, Layer::Release, Layer::Beam(1)] {
            assert!(s.layer(l).is_none(), "{l:?} {curve} {width}");
        }

        // Just above the button.
        let button = (width * 0.24).clamp(0.22, 0.9);
        let (turn, radius) = ((1.0 - button / width) * std::f32::consts::PI * curve, width / (std::f32::consts::TAU * curve.max(1e-6)));
        let across = if curve == 0.0 { Vec3::X * (width - button) / 2.0 } else { Vec3::new(radius * turn.sin(), 0.0, radius * (1.0 - turn.cos())) };
        let bottom = -width * 0.5625 / 2.0;
        s.aim(1, s.pose(SCREEN).offset(across + Vec3::Y * (bottom + button * 0.6)).pos);
        s.run(20);
        assert!(s.layer(Layer::Release).is_some_and(|l| l.alpha == 1.0) && !s.stage.reads_buttons()[1], "{curve} {width}");
        for y in [0.2, 0.7] {
            for x in [0.05, 0.95] {
                s.aim_at(1, Layer::Release, Vec2::new(x, y), aspect);
                assert_eq!((s.stage.reads_buttons()[1], s.stage.wants_buttons()[1]), (true, false), "{curve} {width}: {x} {y}");
            }
        }
        s.aim_at(1, Layer::Release, Vec2::splat(0.4), aspect);
        s.click(1);
        s.hands[1].grab = true;
        s.run(5);
        s.hands[1].grab = false;
        s.run(5);
        s.aim_at(0, Layer::Release, Vec2::splat(0.4), aspect);
        assert_eq!(s.stage.wants_buttons(), [true; 2], "the game does not get the presses that end it");
        s.click(0);
        s.click(1);
        assert!(s.stage.config().screens[0].block_input, "one at a time does nothing");
        s.hands[0].click = true;
        s.run(10);
        s.hands[1].click = true;
        s.run(10);
        let c = &s.stage.config().screens[0];
        assert!(!c.block_input && c.passthrough);
        assert_eq!(s.stage.wants_buttons(), [true; 2], "until they are let go of");
        s.hands.iter_mut().for_each(|h| h.click = false);
        s.run(30);
        assert!(s.pc.did.is_empty(), "nor does the screen: {:?}", s.pc.did);
        assert_eq!(s.stage.wants_buttons(), [false; 2]);
        assert!(s.layer(Layer::Release).is_none());
        s.click(1);
        assert_eq!(s.pc.did.len(), 2);
    }
}

#[test]
fn blocking_input_brings_passthrough_along_and_takes_no_drops() {
    let mut s = Sim::new();
    s.toolbar(Action::ToggleSettings);
    s.run(30);
    let now = |s: &Sim| (s.stage.config().screens[0].passthrough, s.stage.config().screens[0].block_input);
    s.settings(Action::ToggleBlockInput);
    assert_eq!(now(&s), (true, true));
    s.settings(Action::TogglePassthrough);
    assert_eq!(now(&s), (false, false));
    s.settings(Action::ToggleBlockInput);
    s.settings(Action::ToggleSettings);
    s.put_down();
    s.run(200);
    s.aim(1, s.pose(SCREEN).pos);
    s.run(100);
    assert!(s.layer(Layer::Toolbar).is_none());

    let mut s = dragging(true);
    let mut c = s.stage.config().screens;
    c[1].block_input = true;
    s = Sim::with(Config { screens: c, ..Config::default() });
    s.pc.carries = true;
    s.aim(1, Vec3::new(-0.7, 1.6, -1.6));
    s.run(20);
    s.hands[1].click = true;
    s.run(3);
    s.aim(1, OVER_2);
    s.run(40);
    s.hands[1].click = false;
    s.run(40);
    assert!(s.pc.did.iter().all(|d| !d.ends_with('2')), "{:?}", s.pc.did);
}

#[test]
fn everything_makes_way_for_the_dashboard_and_comes_back() {
    let mut s = Sim::complete(two());
    s.dashboard(Action::ToggleKeyboard);
    s.look_at_wrist();
    let list = |s: &Sim| s.stage.layers().into_iter().map(|l| (l.layer, l.pose, l.width, l.alpha)).collect::<Vec<_>>();
    let before = list(&s);
    assert!(before.iter().any(|l| l.0 == WRIST) && before.iter().any(|l| l.0 == KEYS) && before.iter().any(|l| l.0 == SCREEN));
    s.dashboard = true;
    s.run(8);
    assert!(s.stage.layers().iter().all(|l| l.alpha < 0.7), "it fades");
    s.run(20);
    assert!(s.stage.layers().is_empty());
    assert!(s.stage.screens().all(|(_, _, rate)| rate == Some(2)));
    s.pc.did.clear();
    s.aim(1, before.iter().find(|l| l.0 == SCREEN).unwrap().1.pos);
    s.click(1);
    assert!(s.pc.did.is_empty() && s.stage.reads_buttons() == [false; 2]);
    s.hands = Default::default();
    s.run(300);
    s.dashboard = false;
    s.run(30);
    assert_eq!(list(&s), before);

    // What its tab opens is there once it closes, and the tab says so.
    let r = Dashboard.targets(&s.view()).into_iter().find(|t| t.0 == Action::OpenGesture).unwrap().1;
    let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
    s.dashboard = true;
    s.run(30);
    s.pictures.remove(&Layer::Dashboard);
    s.tab = vec![Tab::Move(at), Tab::Down(at), Tab::Up];
    s.run(2);
    assert!(s.stage.layers().is_empty() && s.pictures.contains_key(&Layer::Dashboard));
    s.dashboard = false;
    s.run(30);
    assert!(s.layer(Layer::Widget(2)).is_some_and(|l| l.alpha == 1.0));
}

#[test]
fn growing_keeps_the_bottom_edge_and_the_controls_in_place() {
    let mut s = Sim::new();
    s.toolbar(Action::ToggleLock);
    let bar = s.pose(Layer::Toolbar).pos;
    let r = Toolbar.targets(&View::default()).into_iter().find(|t| t.0 == Action::Bigger).unwrap().1;
    s.aim_at(1, Layer::Toolbar, Vec2::new((r.x + 40.0) / 1116.0, 0.45), 168.0 / 1116.0);
    s.hands[1].click = true;
    s.run(40);
    s.hands[1].click = false;
    s.run(3);
    assert!(s.stage.config().screens[0].width > 2.0);
    assert!(s.pose(Layer::Toolbar).pos.distance(bar) < 1e-3);
}

#[test]
fn a_window_can_be_added_changed_and_closed() {
    let mut s = Sim::new();
    s.dashboard(Action::AddScreen);
    s.press_on(1, Layer::Picker, Picker, Action::Pick(2));
    s.run(30);
    let c = s.stage.config();
    assert_eq!(c.screens[1].source, window("Notes"));
    assert!(s.layer(Layer::Picker).is_none());
    let apart = s.pose(SCREEN).pos.distance(s.pose(Layer::Screen(2)).pos);
    assert!(apart > 1.2, "the new one must not cover the old one: {apart}");

    // Picking a monitor that is already up fetches it instead.
    s.dashboard(Action::AddScreen);
    s.press_on(1, Layer::Picker, Picker, Action::Pick(0));
    assert_eq!(s.stage.config().screens.len(), 2);

    s.put_down();
    s.toolbar(Action::Choose);
    s.run(20);
    s.press_on(1, Layer::Picker, Picker, Action::Pick(1));
    s.run(30);
    assert_eq!(s.stage.config().screens[0].source, Source::Monitor(1));
    assert!(s.layer(SCREEN).is_none(), "the old picture must go");

    s.put_down();
    s.aim_at(1, Layer::Screen(3), Vec2::splat(0.5), 0.5625);
    s.press_on(1, Layer::Toolbar, Toolbar, Action::CloseScreen);
    let left = s.stage.config().screens;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].source, window("Notes"));
}

#[test]
fn each_thing_a_screen_shows_gets_its_own_size_back() {
    // Started anew each time, so the sizes also have to survive that.
    let mut s = Sim::new();
    let turn_to = |s: &mut Sim, n: usize| {
        s.toolbar(Action::Choose);
        s.run(20);
        s.press_on(1, Layer::Picker, Picker, Action::Pick(n));
        s.run(30);
        let c = s.stage.config();
        *s = Sim::with(c);
        s.stage.config().screens[0].clone()
    };
    let desktop = s.stage.config().screens[0].clone();
    turn_to(&mut s, 2);
    (0..3).for_each(|_| s.toolbar(Action::Bigger));
    let notes = s.stage.config().screens[0].clone();
    assert!((notes.width - desktop.width).abs() > 0.05, "{} {}", notes.width, desktop.width);
    let back = turn_to(&mut s, 0);
    assert_eq!((back.source, back.width), (Source::Monitor(0), desktop.width));
    let at = back.place.unwrap().pos;
    s.pc.sources[2] = window("Another page");
    let again = turn_to(&mut s, 2);
    assert_eq!((again.source, again.width), (window("Another page"), notes.width), "whatever its title says now");
    assert!(again.place.unwrap().pos.distance(at) < 1e-3, "only the size changes");
}

#[test]
fn a_closed_window_hides_and_returns_to_its_place() {
    let mut s = Sim::new();
    let was = s.pose(SCREEN);
    s.pc.closed.push(1);
    s.aim(1, was.pos);
    s.run(30);
    assert!(s.layer(SCREEN).is_none());
    assert_eq!(s.stage.wants_buttons(), [false, false], "nothing invisible may take the trigger");
    s.pc.closed.clear();
    s.run(30);
    assert_eq!(s.pose(SCREEN), was);
}

#[test]
fn the_nearest_screen_takes_the_pointer_and_is_drawn_on_top() {
    let mut c = two();
    let at = |z: f32| Some(Pose { pos: Vec3::new(0.0, 1.6, z), rot: Quat::IDENTITY });
    c.screens[0].place = at(-1.0);
    c.screens[1].place = at(-2.0);
    let mut s = Sim::with(c);
    s.aim(1, Vec3::new(0.0, 1.6, -1.0));
    s.run(10);
    assert_eq!(s.pc.at.unwrap().0, 1);
    let sort = |l| s.layer(l).unwrap().sort;
    assert!(sort(SCREEN) > sort(Layer::Screen(2)));
    assert!(sort(Layer::Toolbar) > sort(SCREEN) && sort(Layer::Dot(1)) > sort(Layer::Beam(1)));
}

#[test]
fn an_attached_screen_goes_with_the_hand_and_one_that_follows_catches_up() {
    let mut s = Sim::new();
    let start = s.pose(SCREEN).pos;
    s.toolbar(Action::ToggleSettings);
    s.run(20);
    s.settings(Action::Stay(Stays::Locked));
    assert!(s.pose(SCREEN).pos.distance(start) < 1e-3, "attaching must not move it");
    assert_eq!(s.stage.config().screens[0].anchor.device(), Some("left"), "the hand that did not press");
    s.devices[0] = device("left", Vec3::new(-0.2, 1.25, -0.3));
    s.run(2);
    assert!((s.pose(SCREEN).pos.y - start.y - 0.05).abs() < 1e-3);
    s.settings(Action::NextDevice);
    assert_eq!(s.stage.config().screens[0].anchor.device(), Some("right"));
    let here = s.pose(SCREEN).pos;
    s.settings(Action::Stay(Stays::Follows));
    s.devices[1] = device("right", Vec3::new(0.25, 1.2, -0.3));
    s.run(60);
    assert!(s.pose(SCREEN).pos.distance(here) < 1e-3, "small moves are ignored");
    s.devices[1] = device("right", Vec3::new(0.7, 1.2, -0.3));
    s.run(200);
    assert!((s.pose(SCREEN).pos.x - here.x - 0.5).abs() < 0.01, "all the way to its place");
    s.devices.clear();
    s.run(10);
    assert!(s.layer(SCREEN).is_some(), "a sleeping controller must not lose the screen");
}

#[test]
fn bring_here_always_finds_everything() {
    let mut c = two();
    c.screens[0].place = Some(Pose { pos: Vec3::new(3.0, 0.0, 3.0), rot: Quat::IDENTITY });
    c.screens[1].anchor = Anchor::Locked { device: "gone".into(), offset: Pose::IDENTITY };
    let mut s = Sim::with(c);
    assert!(s.layer(Layer::Screen(2)).is_none());
    s.dashboard(Action::ToggleHideAll);
    assert!(s.layer(SCREEN).is_none());
    s.dashboard(Action::BringHere);
    for l in [SCREEN, Layer::Screen(2)] {
        assert!(s.pose(l).pos.distance(head().pos) < 1.6);
    }
}

#[test]
fn layouts_bring_everything_back() {
    let mut s = Sim::with(two());
    let was = [s.pose(SCREEN), s.pose(Layer::Screen(2))];
    s.dashboard(Action::Layout(1));
    assert_eq!(s.stage.config().screens.len(), 2, "an empty slot changes nothing");
    s.dashboard(Action::SaveLayout);
    s.dashboard(Action::Layout(1));
    s.toolbar(Action::CloseScreen);
    assert_eq!(s.stage.config().screens.len(), 1);
    s.dashboard(Action::BringHere);
    s.dashboard(Action::Layout(1));
    let c = s.stage.config().screens;
    assert!(c[0].place.unwrap().near(was[0]) && c[1].place.unwrap().near(was[1]));
    assert_eq!(s.pose(Layer::Screen(2)), was[1], "one that stayed open keeps its picture");
}

#[test]
fn snapping_only_happens_when_switched_on() {
    for on in [false, true] {
        let mut c = two();
        c.screens[0].snap = on;
        c.screens[0].curve = 0.0;
        c.screens[0].place = Some(Pose { pos: Vec3::new(-0.5, 1.6, -1.6), rot: Quat::IDENTITY });
        c.screens[1].place = Some(Pose { pos: Vec3::new(1.4, 1.6, -1.6), rot: Quat::IDENTITY });
        let mut s = Sim::with(c);
        s.aim(1, Vec3::new(-0.5, 1.6, -1.6));
        s.run(10);
        s.hands[1].grab = true;
        s.run(2);
        s.aim(1, Vec3::new(-0.26, 1.61, -1.6));
        s.run(150);
        let off = s.pose(SCREEN).pos.distance(Vec3::new(-0.22, 1.6, -1.6));
        assert_eq!(off < 1e-3, on, "{off}");
    }
}

#[test]
fn both_hands_type_and_the_keyboard_can_be_carried() {
    let mut s = Sim::new();
    s.dashboard(Action::ToggleKeyboard);
    let keys = Layer::Widget(0);
    for hand in [0, 1] {
        s.aim_at(hand, keys, Vec2::new(0.75, 0.5), 0.5);
    }
    s.hands[0].click = true;
    s.hands[1].click = true;
    s.run(2);
    assert_eq!(s.pc.did, ["type a", "type a"], "at the same time");
    s.put_down();
    assert!(matches!(s.events.borrow().last(), Some(Pointer::Leave)));
    let start = s.pose(keys).pos;
    s.aim_at(1, keys, Vec2::new(0.2, 0.5), 0.5);
    s.hands[1].click = true;
    s.run(2);
    s.aim(1, start + Vec3::new(0.0, -0.3, 0.0));
    s.run(100);
    s.put_down();
    assert!(s.pose(keys).pos.distance(start) > 0.15);
    assert_eq!(s.pc.did.len(), 2, "the handle must not type");
    s.dashboard(Action::ToggleHideAll);
    assert!(s.layer(keys).is_none());
    s.dashboard(Action::ToggleHideAll);
    assert!(s.pose(keys).pos.distance(start) < 1e-3);
}

#[test]
fn settings_are_saved_shortly_after_a_change() {
    let mut s = Sim::new();
    s.run(100);
    s.stage.save_due();
    s.toolbar(Action::ToggleLock);
    assert!(s.stage.save_due().is_none());
    s.run(100);
    assert!(s.stage.save_due().unwrap().screens[0].locked);
    assert!(s.stage.save_due().is_none());
}

const KEYS: Layer = Layer::Widget(0);
const WRIST: Layer = Layer::Widget(1);

impl Sim {
    /// Holds the left forearm across the body and looks at the watch.
    fn look_at_wrist(&mut self) {
        self.look_at_wrist_from(head());
    }

    /// The same for someone who stands or sits elsewhere.
    fn look_at_wrist_from(&mut self, body: Pose) {
        let arm = |rot| Some(body.then(Pose { pos: Vec3::new(0.05, -0.3, -0.35), rot }));
        // Palm down, pointing to the right; the watch faces up and back.
        let rot = Quat::from_mat3(&Mat3::from_cols(Vec3::Z, Vec3::Y, Vec3::NEG_X)) * Quat::from_rotation_z(-0.9);
        self.devices[0].pose = arm(rot);
        self.run(5);
        // It appears once the eyes are on it, so try each way to hold it.
        for turn in 0..24 {
            let roll = Quat::from_rotation_z(turn as f32 * std::f32::consts::TAU / 24.0);
            self.devices[0].pose = arm(rot * roll);
            self.head = Some(Pose { rot: body.rot * Quat::from_rotation_x(-0.75), ..body });
            self.run(40);
            if self.layer(WRIST).is_some_and(|w| w.alpha == 1.0) {
                return;
            }
        }
        panic!("the wrist menu never showed");
    }

    fn aspect(&self, l: Layer) -> f32 {
        self.pictures[&l].height() as f32 / self.pictures[&l].width() as f32
    }

    /// What the head sees, drawn the way SteamVR would.
    fn photograph(&self, name: &str, eye: Pose, (w, h): (u32, u32), wide: f32) {
        let mut out = Pixmap::new(w, h).unwrap();
        let mut layers = self.stage.layers();
        layers.sort_by_key(|l| l.sort);
        for (i, px) in out.pixels_mut().iter_mut().enumerate() {
            let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
            let dir = Vec3::new((x / w as f32 - 0.5) * wide, (0.5 - y / h as f32) * wide * h as f32 / w as f32, -1.0);
            let ray = Ray { origin: eye.pos, dir: (eye.rot * dir).normalize() };
            let sky = (eye.rot * dir).normalize().y * 0.5 + 0.5;
            let mut c = [90.0 + 90.0 * sky, 120.0 + 40.0 * sky, 130.0 + 40.0 * (1.0 - sky)];
            for l in &layers {
                let p = self.pictures.get(&l.layer);
                let aspect = l.height.map(|h| h / l.width).unwrap_or(p.map_or(0.5625, |p| p.height() as f32 / p.width() as f32));
                let Some(hit) = hit_curved(ray, l.pose, Vec2::new(l.width, l.width * aspect), l.curve) else { continue };
                let (rgb, a) = match p {
                    Some(p) => {
                        let at = |t: f32, n: u32| ((t * n as f32) as u32).min(n - 1);
                        let q = p.pixel(at(hit.uv.x, p.width()), at(hit.uv.y, p.height())).unwrap();
                        ([q.red(), q.green(), q.blue()].map(f32::from), q.alpha() as f32 / 255.0)
                    }
                    None => ([40.0 + 60.0 * hit.uv.x, 60.0, 90.0 + 90.0 * hit.uv.y], 1.0),
                };
                c = std::array::from_fn(|i| c[i] * (1.0 - a * l.alpha) + rgb[i] * l.alpha);
            }
            *px = tiny_skia::ColorU8::from_rgba(c[0] as u8, c[1] as u8, c[2] as u8, 255).premultiply();
        }
        std::fs::create_dir_all("preview").unwrap();
        out.save_png(format!("preview/{name}.png")).unwrap();
    }
}

#[test]
fn a_slider_on_the_real_keyboard_follows_the_hand_and_keys_click() {
    let mut s = Sim::complete(Config::default());
    s.dashboard(Action::ToggleKeyboard);
    s.run(30);
    let spot = |x: f32, y: f32| Vec2::new(x / 1440.0, y / 766.0);
    let press = |s: &mut Sim, x, y| {
        s.aim_at(1, KEYS, spot(x, y), s.aspect(KEYS));
        s.click(1);
    };
    press(&mut s, 700.0, 400.0);
    assert!(s.pc.clicks.is_empty(), "off until someone wants it");
    press(&mut s, 1317.0, 697.0);
    press(&mut s, 720.0, 510.0);
    let half = Click::Now { volume: 0.5, deep: false };
    assert_eq!(s.pc.clicks.last(), Some(&half));
    s.aim_at(1, KEYS, spot(1174.0, 510.0), s.aspect(KEYS));
    s.run(2);
    s.hands[1].click = true;
    s.run(2);
    s.aim_at(1, KEYS, spot(1390.0, 560.0), s.aspect(KEYS));
    s.run(2);
    assert_eq!(s.pc.clicks.last(), Some(&Click::Now { volume: 1.0, deep: false }), "also when the hand strays off the slider");
    s.hands[1].click = false;
    s.run(200);
    assert_eq!(s.stage.config().widgets["keyboard"]["click_volume"], 1.0);
    press(&mut s, 1317.0, 697.0);
    s.pc.clicks.clear();
    press(&mut s, 700.0, 400.0);
    assert!(s.pc.clicks.contains(&Click::Soon) && matches!(s.pc.clicks.last(), Some(Click::Now { volume, .. }) if *volume == 1.0), "{:?}", s.pc.clicks);
}

#[test]
fn the_real_keyboard_opens_from_the_wrist_and_types() {
    let mut s = Sim::complete(Config::default());
    s.run(30);
    assert!(s.layer(WRIST).is_none(), "not while the wrist is turned away");
    s.look_at_wrist();
    s.aim_at(1, WRIST, Vec2::new(0.32, 0.595), s.aspect(WRIST));
    s.click(1);
    assert!(s.layer(KEYS).is_some());
    s.head = Some(head());
    s.devices[0].pose = None;
    s.put_down();
    s.run(60);
    assert!(s.layer(WRIST).is_none(), "gone with its controller");
    s.pc.did.clear();
    s.aim_at(1, KEYS, Vec2::new(0.35, 0.5), s.aspect(KEYS));
    s.click(1);
    assert!(s.pc.did.len() == 1 && s.pc.did[0].starts_with("type"), "{:?}", s.pc.did);
    s.dashboard(Action::ToggleKeyboard);
    s.run(30);
    assert!(s.layer(KEYS).is_none());
    assert!(s.stage.config().widgets.contains_key("keyboard"));
}

/// A spot on the wrist menu, in the units of its design.
fn on_menu(s: &Sim, x: f32, y: f32) -> Vec2 {
    let p = &s.pictures[&WRIST];
    Vec2::new((x + 14.0) * 1.5 / p.width() as f32, (y + 14.0) * 1.5 / p.height() as f32)
}

/// Holds one button on a panel, moves the hand and lets go. How far the panel went.
fn tug(s: &mut Sim, l: Layer, uv: Vec2, press: fn(&mut HandInput, bool)) -> f32 {
    s.aim_at(1, l, uv, s.aspect(l));
    let before = s.pose(l).pos;
    press(&mut s.hands[1], true);
    s.run(3);
    s.hands[1].aim.as_mut().unwrap().pos += Vec3::new(0.03, 0.04, 0.0);
    s.run(60);
    press(&mut s.hands[1], false);
    s.run(60);
    s.pose(l).pos.distance(before)
}

#[test]
fn drag_bars_are_switched_off_separately_and_the_grip_still_works() {
    let trigger: fn(&mut HandInput, bool) = |h, on| h.click = on;
    let grip: fn(&mut HandInput, bool) = |h, on| h.grab = on;
    let mut s = Sim::complete(Config::default());
    s.look_at_wrist();
    let bar = on_menu(&s, 440.0, 15.0);
    assert!(tug(&mut s, WRIST, bar, trigger) > 0.03, "the bar moves the wrist menu");
    let moved = s.stage.config().widgets["wrist"]["offset"].clone();
    // It keeps its new place on the arm.
    let arm = s.devices[0].pose.unwrap();
    let place = arm.inverse().then(s.pose(WRIST));
    s.devices[0].pose = Some(arm.offset(Vec3::new(0.02, 0.0, 0.01)));
    s.run(30);
    assert!(s.devices[0].pose.unwrap().inverse().then(s.pose(WRIST)).near(place));

    let press = |s: &mut Sim, x: f32, y: f32| {
        s.aim_at(1, WRIST, on_menu(s, x, y), s.aspect(WRIST));
        s.click(1);
    };
    press(&mut s, 770.0, 54.0);
    press(&mut s, 531.0, 54.0);
    press(&mut s, 642.0, 113.0);
    let bars = |s: &Sim| (s.stage.config().wrist_bar, s.stage.config().window_bars);
    assert_eq!(bars(&s), (false, true));
    assert_eq!(s.stage.config().widgets["wrist"]["offset"], moved);
    assert!(tug(&mut s, WRIST, bar, trigger) < 1e-3, "no bar, so the trigger does nothing");
    assert!(tug(&mut s, WRIST, bar, grip) > 0.03);
    press(&mut s, 642.0, 225.0);
    assert_eq!(bars(&s), (false, false));

    // The keyboard and the screens go by the other switch.
    for on in [true, false] {
        let mut s = Sim::complete(Config { window_bars: on, ..Config::default() });
        s.dashboard(Action::ToggleKeyboard);
        s.run(30);
        let handle = Vec2::new(0.5, 682.0 / s.pictures[&KEYS].height() as f32);
        assert_eq!(tug(&mut s, KEYS, handle, trigger) > 0.03, on);
        assert!(tug(&mut s, KEYS, handle, grip) > 0.03);
        s.dashboard(Action::ToggleKeyboard);
        s.put_down();

        s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
        let has_bar = Toolbar.targets(&s.view()).iter().any(|t| t.0 == Action::Grab);
        assert_eq!(has_bar, on);
        // Without the bar its place is empty, and nothing there takes the pointer.
        let t = s.layer(Layer::Toolbar).unwrap();
        let at = t.pose.offset(Vec3::new(-0.45 * t.width, 0.0, 0.0)).pos;
        s.aim(1, at);
        s.run(3);
        assert_eq!(s.stage.wants_buttons()[1], on);
        // The buttons still sit where they are drawn.
        s.toolbar(Action::ToggleLock);
        assert!(s.stage.config().screens[0].locked);
        s.toolbar(Action::ToggleLock);
        s.toolbar(Action::ToggleSettings);
        s.run(30);
        assert!(s.layer(Layer::Settings).is_some());
        let before = s.pose(SCREEN).pos;
        s.put_down();
        s.aim_at(1, SCREEN, Vec2::new(0.1, 0.2), 0.5625);
        s.hands[1].grab = true;
        s.run(3);
        s.hands[1].aim.as_mut().unwrap().pos.x -= 0.2;
        s.run(60);
        assert!(s.pose(SCREEN).pos.distance(before) > 0.1);
    }
}

#[test]
fn drag_bars_go_to_any_side() {
    let trigger: fn(&mut HandInput, bool) = |h, on| h.click = on;
    for curve in [0.0, 0.11, 0.3] {
        for edge in [Edge::Top, Edge::Left, Edge::Right] {
            let screen = ScreenConfig { curve, ..Default::default() };
            let mut s = Sim::complete(Config { screens: vec![screen], bar_edge: edge, ..Config::default() });
            s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
            assert!(Toolbar.targets(&s.view()).iter().all(|t| t.0 != Action::Grab));
            let bar = s.layer(Layer::Grip).unwrap();
            // Beside the screen, not over it, seen from the head.
            let p = &s.pictures[&Layer::Grip];
            let half = Vec2::new(bar.width, bar.width * p.height() as f32 / p.width() as f32) * 0.45;
            let on = s.layer(SCREEN).unwrap();
            for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                let at = bar.pose.offset(Vec3::new(x * half.x, y * half.y, 0.0)).pos;
                let ray = Ray { origin: head().pos, dir: (at - head().pos).normalize() };
                assert!(hit_curved(ray, on.pose, Vec2::new(on.width, on.width * 0.5625), curve).is_none(), "{edge:?} at curve {curve}");
            }
            let before = s.pose(SCREEN).pos;
            assert!(tug(&mut s, Layer::Grip, Vec2::splat(0.5), trigger) > 0.03, "{edge:?} at curve {curve}");
            assert!(s.pose(SCREEN).pos.distance(before) > 0.03);
        }
    }

    // A window's own choice comes before the general one.
    let mut s = Sim::complete(Config::default());
    s.toolbar(Action::ToggleSettings);
    s.settings(Action::PlaceBar(Some(Edge::Left)));
    s.toolbar(Action::ToggleSettings);
    assert_eq!(s.stage.config().screens[0].bar_edge, Some(Edge::Left));
    assert_eq!(s.pictures[&Layer::Grip].width(), 120);
    s.put_down();
    s.look_at_wrist();
    // The settings, the page of bars, and there "Top".
    for (x, y) in [(770.0, 54.0), (531.0, 54.0), (592.0, 281.0)] {
        s.aim_at(1, WRIST, on_menu(&s, x, y), s.aspect(WRIST));
        s.click(1);
    }
    assert_eq!(s.stage.config().bar_edge, Edge::Top);
    s.head = Some(head());
    s.devices[0].pose = None;
    s.put_down();
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    assert!(s.pose(Layer::Grip).pos.x < -0.5, "still on the left");

    // The hidden toolbar and the bar come out together, from either place.
    let hidden = ScreenConfig { hide_bar: true, bar_edge: Some(Edge::Right), ..Default::default() };
    let mut s = Sim::complete(Config { screens: vec![hidden], ..Config::default() });
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    assert!(s.layer(Layer::Grip).is_none());
    s.aim_at(1, SCREEN, Vec2::new(1.05, 0.5), 0.5625);
    s.run(40);
    assert!(s.layer(Layer::Grip).is_some() && s.layer(Layer::Toolbar).is_some());

    // The keyboard and the menus.
    for (edge, x, y) in [("top", 0.5, 0.037), ("left", 0.0236, 0.487), ("right", 0.9764, 0.487), ("bottom", 0.5, 0.912)] {
        let widgets = serde_json::json!({ "bar_edge": edge });
        let clock = || Clock { hour: 21, minute: 41, hours24: true, month: 12, day: 26, weekday: 6 };
        let wrist = Wrist::new(&widgets, Default::default(), clock);
        let all: Vec<Box<dyn Widget>> = vec![Box::new(RealKeyboard::new(&widgets)), Box::new(wrist), Box::new(Gesture::new(&widgets))];
        let mut s = Sim::wearing(Config::default(), all);
        s.dashboard(Action::ToggleKeyboard);
        assert!(tug(&mut s, KEYS, Vec2::new(x, y), trigger) > 0.03, "{edge}");
        s.dashboard(Action::ToggleKeyboard);
        s.dashboard(Action::OpenGesture);
        let menu = Layer::Widget(2);
        let at = match edge {
            "top" => Vec2::new(0.5, 39.0 / 1284.0),
            "bottom" => Vec2::new(0.5, 1221.0 / 1284.0),
            "left" => Vec2::new(43.0 / 840.0, 0.5),
            _ => Vec2::new(797.0 / 840.0, 0.5),
        };
        assert!(tug(&mut s, menu, at, trigger) > 0.03, "{edge}");
        assert_eq!(s.stage.config().widgets["gesture"]["bar_edge"], edge);
    }
}

/// The sides of a bent screen come forward, but never past its menu.
#[test]
fn a_bent_screen_never_covers_its_settings() {
    for width in [0.4, 1.0, 1.85, 6.0] {
        for distance in [0.8, 2.0] {
            let mut c = Config::default();
            c.screens[0].width = width;
            c.screens[0].curve = 0.3;
            c.screens[0].place = Some(Pose { pos: Vec3::new(0.0, 1.6, -distance), rot: Quat::IDENTITY });
            // Another one, closer by and just as bent.
            c.screens.push(ScreenConfig { place: Some(Pose { pos: Vec3::new(0.0, 1.6, -0.7), rot: Quat::IDENTITY }), ..c.screens[0].clone() });
            c.screens[1].source = window("Notes");
            let mut s = Sim::with(c);
            s.pc.closed.push(2);
            s.toolbar(Action::ToggleSettings);
            s.run(60);
            s.pc.closed.clear();
            s.run(30);
            let what = format!("{width} m wide, {distance} m away");
            let menu = s.layer(Layer::Settings).unwrap_or_else(|| panic!("no menu: {what}"));
            let sort = |l| s.layer(l).unwrap().sort;
            assert!(menu.sort > sort(SCREEN) && menu.sort > sort(Layer::Screen(2)), "{what}");
            let h = Settings::SIZE.1 as f32 / Settings::SIZE.0 as f32;
            let screen = s.layer(SCREEN).unwrap();
            for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.0, 0.0)] {
                let at = menu.pose.offset(Vec3::new(x, y * h, 0.0) * menu.width).pos;
                let ray = Ray { origin: at + Vec3::Z, dir: Vec3::NEG_Z };
                if let Some(hit) = hit_curved(ray, screen.pose, Vec2::new(width, width * 0.5625), 0.3) {
                    assert!(hit.distance > 1.03, "the screen is before the menu: {what}, {}", hit.distance);
                }
            }
            s.settings(Action::ToggleLock);
            assert!(s.stage.config().screens[0].locked, "the menu cannot be pressed: {what}");
        }
    }
}

/// Whatever is opened must be usable, also when a screen is in the way.
#[test]
fn a_keyboard_behind_a_bent_screen_can_still_be_used() {
    let mut c = Config::default();
    c.screens[0].width = 1.0;
    c.screens[0].curve = 0.3;
    c.screens[0].place = Some(Pose { pos: Vec3::new(0.0, 1.35, -0.35), rot: Quat::IDENTITY });
    let mut s = Sim::complete(c);
    s.dashboard(Action::ToggleKeyboard);
    s.run(30);
    assert!(s.layer(KEYS).unwrap().sort > s.layer(SCREEN).unwrap().sort);
    s.pc.did.clear();
    s.aim_at(1, KEYS, Vec2::new(0.35, 0.5), s.aspect(KEYS));
    s.click(1);
    assert!(s.pc.did.iter().any(|d| d.starts_with("type")), "{:?}", s.pc.did);
}

/// Straight after opening, nothing may be in the way of anything else.
#[test]
fn the_keyboard_leaves_the_toolbar_in_reach() {
    let mut s = Sim::complete(Config::default());
    s.dashboard(Action::ToggleKeyboard);
    s.toolbar(Action::ToggleSettings);
    assert!(s.layer(Layer::Settings).is_some());
    s.settings(Action::ToggleLock);
    assert!(s.stage.config().screens[0].locked);
}

#[test]
fn the_picture_frame_gets_both_hands_to_itself() {
    let mut s = Sim::new();
    s.aim(1, s.pose(SCREEN).pos);
    s.run(10);
    s.framing = true;
    s.click(1);
    assert!(s.pc.did.is_empty());
    assert!(s.layer(Layer::Beam(1)).is_none());
    s.framing = false;
    s.dashboard(Action::TakePicture);
    assert_eq!(s.pc.did, ["picture"]);
}

#[test]
fn screens_out_of_view_rest_but_only_hide_when_told_to() {
    for (save_power, auto_hide) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut c = Config::default();
        c.screens[0].save_power = save_power;
        c.screens[0].auto_hide = auto_hide;
        let mut s = Sim::with(c);
        let rate = |s: &Sim| s.stage.screens().next().unwrap().2;
        let turn = |s: &mut Sim, degrees: f32, frames| {
            s.head = Some(Pose { rot: Quat::from_rotation_y(degrees.to_radians()), ..head() });
            s.run(frames);
        };
        // Beside the screen, where its edge can still be seen.
        turn(&mut s, 70.0, 150);
        assert_eq!(s.layer(SCREEN).is_none(), auto_hide);
        assert_eq!(rate(&s), Some(if auto_hide { 2 } else if save_power { 15 } else { 60 }));
        // Nothing hidden takes the trigger away from the game.
        s.aim(1, Vec3::new(0.0, 1.75, -1.4));
        s.run(5);
        assert_eq!(s.stage.wants_buttons()[1], !auto_hide);
        s.hands = Default::default();
        turn(&mut s, 180.0, 150);
        assert_eq!(rate(&s) == Some(60), !save_power && !auto_hide);
        turn(&mut s, 0.0, 1);
        assert_eq!(rate(&s), Some(60), "awake at once");
        s.run(20);
        assert_eq!(s.layer(SCREEN).unwrap().alpha, 1.0);
    }
}

#[test]
fn a_screen_in_use_never_hides() {
    let mut s = Sim::new();
    s.toolbar(Action::ToggleSettings);
    s.run(20);
    s.settings(Action::ToggleAutoHide);
    assert!(s.stage.config().screens[0].auto_hide);
    let away = Some(Pose { rot: Quat::from_rotation_y(3.0), ..head() });
    s.head = away;
    s.run(200);
    assert!(s.layer(SCREEN).is_some(), "its settings are open");
    s.head = Some(head());
    s.settings(Action::ToggleSettings);
    s.aim(1, s.pose(SCREEN).pos);
    s.run(10);
    s.hands[1].grab = true;
    s.run(5);
    s.head = away;
    s.run(200);
    assert!(s.layer(SCREEN).is_some(), "it is being carried");
    s.hands = Default::default();
    s.run(200);
    assert!(s.layer(SCREEN).is_none());
    s.dashboard(Action::BringHere);
    assert!(s.layer(SCREEN).is_some());
}

impl Sim {
    /// The right controller taps twice behind the left wrist, and leaves.
    fn tap_wrist(&mut self) {
        let left = Vec3::new(-0.1, 1.2, -0.35);
        let ease = |x: f32| x * x * (3.0 - 2.0 * x);
        // Frames, and the height over the wrist at the end of them.
        for (frames, from, to) in [(40, 0.3, 0.07), (9, 0.07, 0.0), (3, 0.0, 0.0), (12, 0.0, 0.07), (9, 0.07, 0.0), (3, 0.0, 0.0), (30, 0.0, 0.3), (60, 0.3, 0.3)] {
            for f in 1..=frames {
                let x = f as f32 / frames as f32;
                let part = if to == 0.0 { x.powf(1.7) } else { ease(x) };
                self.devices = vec![device("left", left), device("right", left + Vec3::new(0.01, 0.07 + from + (to - from) * part, 0.14))];
                self.run(1);
            }
        }
    }
}

#[test]
fn a_recorded_wrist_tap_hides_everything_and_brings_it_back() {
    const TAP: Layer = Layer::Widget(2);
    let mut s = Sim::complete(Config::default());
    s.dashboard(Action::ToggleKeyboard);
    s.tap_wrist();
    assert!(s.layer(SCREEN).is_some(), "not before it is recorded");
    s.dashboard(Action::OpenGesture);
    s.aim_at(1, TAP, Vec2::new(0.5, 0.506), s.aspect(TAP));
    s.click(1);
    s.put_down();
    (0..5).for_each(|_| s.tap_wrist());
    let saved = &s.stage.config().widgets["gesture"];
    assert_eq!(saved["takes"].as_array().map(Vec::len), Some(5));
    s.tap_wrist();
    assert!(s.layer(SCREEN).is_some(), "only a try while the menu is open");
    // The cross at the top.
    s.aim_at(1, TAP, Vec2::new(0.87, 0.067), s.aspect(TAP));
    s.click(1);
    s.put_down();
    assert!(s.layer(TAP).is_none());
    let was = (s.pose(SCREEN), s.pose(KEYS));
    s.tap_wrist();
    assert!(s.layer(SCREEN).is_none() && s.layer(KEYS).is_none());
    s.framing = true;
    s.tap_wrist();
    assert!(s.layer(SCREEN).is_none(), "not while framing a picture");
    s.framing = false;
    s.tap_wrist();
    assert_eq!((s.pose(SCREEN), s.pose(KEYS)), was);
}

/// Not a check: `cargo test --test headset -- --ignored` saves these to ./preview.
#[test]
#[ignore]
fn draws_pictures_of_the_room() {
    let mut s = Sim::complete(Config { screens: [lumas(4).screens, vec![ScreenConfig::default()]].concat(), ..Config::default() });
    for (name, side) in [("left", Side::Left), ("top", Side::Top), ("right", Side::Right)] {
        let mut c = lumas(4);
        c.lumas.side = Some(side);
        let mut s = Sim::complete(c);
        s.open_dock();
        s.aim_at(1, star(2), Vec2::splat(0.5), 1.0);
        s.photograph(&format!("room-stars-{name}"), s.head.unwrap(), (1500, 900), 2.0);
    }
    for (i, title) in ["Chat", "Music"].iter().enumerate() {
        s.pc.icons.insert(title.to_string(), Icon(std::sync::Arc::new(luma_ovr::ui::shrunk(&luma_ovr::ui::app_icon(&luma_ovr::ui::READY[i + 1].1), 128))));
    }
    s.open_dock();
    let wrist = s.head.unwrap();
    s.photograph("room-dock", wrist, (1600, 1100), 1.7);
    s.dock(Press::Go(Page::Apps(None)));
    s.photograph("room-dock-apps", wrist, (1600, 1100), 1.7);
    s.dock(Press::Go(Page::Windows));
    s.dock(Press::Close);
    s.poke(1, 3);
    s.look_ahead();
    s.poke(2, 3);
    s.run(20);
    s.photograph("room-luma-opens", s.head.unwrap(), (1400, 1000), 2.4);
    s.look_ahead();
    s.photograph("room-lumas", head(), (1400, 900), 2.4);
    s.aim_at(1, Layer::Screen(1), Vec2::splat(0.5), 0.5625);
    s.hands[1].grab = true;
    s.run(3);
    s.hands[1].aim.as_mut().unwrap().pos.y += 0.25;
    let (mut frame, mut gone) = (0, 0);
    while gone < 60 {
        s.run(1);
        gone += (s.stage.lumas_out().len() < 2) as i32;
        if [6, 16, 26, 45].contains(&gone) {
            s.photograph(&format!("room-burst-{frame}"), head(), (1000, 800), 2.4);
            frame += 1;
        }
    }
    let mut s = Sim::complete(two());
    s.dashboard(Action::ToggleKeyboard);
    s.toolbar(Action::ToggleSettings);
    s.run(30);
    s.photograph("room-settings", head(), (1400, 1100), 2.4);
    let mut b = Sim::with(Config { screens: vec![ScreenConfig { curve: 0.2, block_input: true, passthrough: true, ..Default::default() }], ..Config::default() });
    let corner = b.pose(SCREEN).offset(Vec3::new(0.6, -0.4, 0.4)).pos;
    (0..2).for_each(|i| b.aim(i, corner));
    b.hands[0].click = true;
    b.run(20);
    b.hands[0].click = false;
    b.run(3);
    b.hands[0].click = true;
    b.run(3);
    b.photograph("room-release", head(), (1400, 900), 2.2);
    s.toolbar(Action::ToggleSettings);
    s.dashboard(Action::AddScreen);
    s.aim_at(1, Layer::Picker, Vec2::new(0.5, 0.4), 960.0 / 900.0);
    s.photograph("room-picker", head(), (1400, 1100), 2.4);
    let mut s = dragging(true);
    s.aim(1, OVER_2);
    s.run(30);
    s.photograph("room-carried", head(), (1400, 900), 2.2);
    let mut s = Sim::complete(Config::default());
    s.look_at_wrist();
    let bar = on_menu(&s, 440.0, 15.0);
    s.aim_at(1, WRIST, bar, s.aspect(WRIST));
    s.photograph("room-wrist", s.head.unwrap(), (1000, 900), 1.4);
}

#[test]
fn a_theme_is_picked_mixed_and_kept() {
    use luma_ovr::ui::{Mix, Mixer, Theme, READY};
    let mut s = Sim::new();
    let page = |s: &Sim| View { mixer: Some(Mixer::new(s.stage.settings().theme)), own_theme: s.stage.settings().own_theme, ..View::default() };
    let spot = |v: &View, a: Action| {
        let r = Dashboard.targets(v).into_iter().find(|t| t.0 == a).unwrap().1;
        Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let tab = |s: &mut Sim, events: Vec<Tab>| {
        s.dashboard = true;
        s.tab = events;
        s.run(2);
    };
    s.dashboard(Action::ToggleTheme);
    let purple = spot(&page(&s), Action::ReadyTheme(1));
    tab(&mut s, vec![Tab::Move(purple), Tab::Down(purple), Tab::Up]);
    assert_eq!((s.stage.settings().theme, s.stage.settings().own_theme), (READY[1].1, None));

    // A slider keeps hold though the pointer drifts off it, and past its end.
    let tint = spot(&page(&s), Action::Mix(Mix::GlassTint));
    tab(&mut s, vec![Tab::Move(tint), Tab::Down(tint), Tab::Move(tint + Vec2::new(900.0, -200.0))]);
    assert_eq!(s.stage.settings().theme, READY[1].1, "nothing else is redrawn before the slider is let go");
    tab(&mut s, vec![Tab::Up]);
    let mine = s.stage.settings().theme;
    assert_eq!((mine.accent, mine.glass.tint, s.stage.settings().own_theme), (READY[1].1.accent, 1.0, Some(mine)));

    // Trying another one does not lose it.
    let (first, own) = (spot(&page(&s), Action::ReadyTheme(0)), spot(&page(&s), Action::OwnTheme));
    tab(&mut s, vec![Tab::Move(first), Tab::Down(first), Tab::Up]);
    assert_eq!(s.stage.settings().theme, Theme::default());
    tab(&mut s, vec![Tab::Move(own), Tab::Down(own), Tab::Up]);
    assert_eq!(s.stage.config().theme, mine);
}

#[test]
fn updates_are_steered_from_the_dashboard() {
    use luma_ovr::update::{Offer, Phase, SharedUpdates, Wish};
    use std::time::Duration;
    let updates = SharedUpdates::default();
    updates.set_auto(true);
    let mut s = Sim::new();
    s.stage = Stage::new(Config::default(), Vec::new(), false).updating(updates.clone());
    s.run(30);
    let press = |s: &mut Sim, page: Option<usize>, a| {
        let v = View { updates: page, update: updates.now(), ..View::default() };
        let r = Dashboard.targets(&v).into_iter().find(|t| t.0 == a).unwrap().1;
        let at = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        s.dashboard = true;
        s.tab = vec![Tab::Move(at), Tab::Down(at), Tab::Up];
        s.run(2);
    };
    updates.change(|n| n.updated = true);
    press(&mut s, None, Action::ToggleUpdates);
    assert!(!updates.now().updated, "seen");
    let asked = || updates.wait(Duration::ZERO);
    press(&mut s, Some(0), Action::ToggleAutoUpdate);
    assert_eq!((updates.auto(), s.stage.config().auto_update, asked()), (false, false, None));
    press(&mut s, Some(0), Action::UpdateNow);
    assert_eq!(asked(), Some(Wish::Look));
    updates.change(|n| (n.phase, n.offer) = (Phase::Found, Some(Offer::example())));
    press(&mut s, Some(0), Action::MoreNews);
    press(&mut s, Some(0), Action::UpdateNow);
    assert_eq!(asked(), Some(Wish::Get));
    assert!(!s.stage.quit(), "not before it is here");
    updates.change(|n| n.phase = Phase::Ready);
    assert!(s.stage.quit());
    press(&mut s, Some(0), Action::ToggleAutoUpdate);
    assert_eq!((updates.auto(), asked()), (true, Some(Wish::Look)));
}

/// Someone at a spot in the room, facing so many degrees to the left of north.
fn person(x: f32, y: f32, z: f32, left: f32) -> Pose {
    Pose { pos: Vec3::new(x, y, z), rot: Quat::from_rotation_y(left.to_radians()) }
}

/// On the bed: further back, lower, facing west.
fn on_bed() -> Pose {
    person(1.5, 1.1, 2.0, 90.0)
}

const SECOND: Layer = Layer::Screen(2);

fn same(a: Pose, b: Pose) -> bool {
    a.pos.distance(b.pos) < 0.01 && a.rot.angle_between(b.rot) < 0.01
}

impl Sim {
    fn go(&mut self, to: Pose) {
        self.head = Some(to);
        self.run(300);
    }

    fn from(&self, at: Pose, l: Layer) -> Pose {
        at.inverse().then(self.pose(l))
    }

    /// Presses one of the big keys of the wrist menu, counted from the left.
    fn wrist_key(&mut self, body: Pose, key: usize) {
        self.devices = vec![device("left", body.pos), device("right", body.pos)];
        self.look_at_wrist_from(body);
        let w = self.layer(WRIST).unwrap();
        let uv = Vec2::new((108.0 + 138.3 * key as f32) / 908.0, 0.595);
        let at = w.pose.offset(Vec3::new((uv.x - 0.5) * w.width, (0.5 - uv.y) * w.width * self.aspect(WRIST), 0.0)).pos;
        let pos = body.then(Pose { pos: Vec3::new(0.2, -0.2, -0.05), rot: Quat::IDENTITY }).pos;
        self.hands[1].aim = Some(Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - pos).normalize()) });
        self.run(20);
        self.click(1);
        self.hands = Default::default();
        self.devices = Vec::new();
        self.go(body);
    }

    /// Carries a screen to a spot in the room, held at this distance.
    fn drag(&mut self, l: Layer, to: Vec3) {
        let body = self.head.unwrap();
        let from = body.offset(Vec3::new(0.2, -0.3, -0.1)).pos;
        let point = |at: Vec3| Some(Pose { pos: from, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - from).normalize()) });
        self.hands[1].aim = point(self.pose(l).pos);
        self.run(20);
        self.hands[1].grab = true;
        self.run(3);
        self.hands[1].aim = point(to);
        self.run(150);
        self.hands[1].grab = false;
        self.run(3);
        self.hands = Default::default();
        self.run(30);
    }
}

const RECENTER: usize = 3;
const HIDE_ALL: usize = 5;

#[test]
fn recentering_puts_everything_around_the_person_again() {
    let mut c = two();
    c.screens[1].locked = true;
    let mut s = Sim::complete(c);
    s.dashboard(Action::ToggleKeyboard);
    let all = [SCREEN, SECOND, KEYS];
    let was = all.map(|l| s.from(head(), l));
    assert!(was[1].pos.x.abs() > 1.0, "one is to the side");
    let old = s.pose(SCREEN);
    s.go(on_bed());
    assert_eq!(s.pose(SCREEN), old, "nothing moves by itself");
    s.wrist_key(on_bed(), RECENTER);
    for (l, was) in all.into_iter().zip(was) {
        assert!(same(s.from(on_bed(), l), was), "{l:?}: {:?}, not {was:?}", s.from(on_bed(), l));
    }
    // Once more changes nothing, and neither does looking around first.
    let now = all.map(|l| s.pose(l));
    s.wrist_key(on_bed(), RECENTER);
    assert_eq!(all.map(|l| s.pose(l)), now);
    // Back at the desk everything is as it was, also after a restart.
    s = Sim::complete(s.stage.config());
    s.go(head());
    s.wrist_key(head(), RECENTER);
    assert!(same(s.from(head(), SCREEN), was[0]) && same(s.from(head(), SECOND), was[1]));
}

#[test]
fn only_the_heading_counts_and_glances_do_not() {
    let mut s = Sim::complete(two());
    let was = s.from(head(), SECOND);
    s.go(on_bed());
    // The head goes down and to the side to see the wrist.
    s.look_at_wrist_from(person(1.5, 1.1, 2.0, 115.0));
    s.head = Some(Pose { rot: on_bed().rot * Quat::from_euler(glam::EulerRot::YXZ, 0.45, -0.8, 0.3), ..on_bed() });
    s.wrist_key(person(1.5, 1.1, 2.0, 115.0), RECENTER);
    let off = s.from(on_bed(), SECOND);
    assert!(off.pos.distance(was.pos) < 0.2, "{off:?}, not {was:?}");
    assert!((s.pose(SECOND).rot * Vec3::Y).y > 0.9999, "upright");
}

#[test]
fn moving_a_screen_keeps_what_is_in_front_unless_done_from_elsewhere() {
    let mut s = Sim::complete(two());
    // Turned to the side one to move it, a step away.
    s.go(person(0.3, 1.6, 0.2, -65.0));
    s.drag(SECOND, Vec3::new(1.6, 1.9, -0.2));
    let was = [SCREEN, SECOND].map(|l| s.from(head(), l));
    s.go(on_bed());
    s.wrist_key(on_bed(), RECENTER);
    assert!(same(s.from(on_bed(), SCREEN), was[0]) && same(s.from(on_bed(), SECOND), was[1]));
    // One is brought to the desk by hand. The other then comes to its place
    // there too, and the first stays.
    let desk = person(-1.5, 1.6, -1.0, 0.0);
    let ahead = |s: &mut Sim| s.screen_place(0, desk.then(Pose { pos: Vec3::new(0.0, 0.1, -1.2), rot: Quat::IDENTITY }));
    s.go(desk);
    let c = ahead(&mut s);
    let mut s = Sim::complete(c);
    s.go(desk);
    s.drag(SCREEN, desk.pos + Vec3::new(0.3, 0.1, -1.2));
    let put = s.pose(SCREEN);
    s.wrist_key(desk, RECENTER);
    assert!(same(s.pose(SCREEN), put), "it was put there for here");
    assert!(same(s.from(desk, SECOND), was[1]));
}

impl Sim {
    /// The settings with one screen standing somewhere else.
    fn screen_place(&self, i: usize, at: Pose) -> Config {
        let mut c = self.stage.config();
        c.screens[i].place = Some(at);
        c
    }
}

#[test]
fn a_single_screen_turned_along_by_hand_is_in_front() {
    let mut s = Sim::complete(Config::default());
    let west = person(0.0, 1.6, 0.0, 90.0);
    s.dashboard(Action::BringHere);
    s.go(west);
    // Reached for behind the shoulder and swung round to the west.
    let c = s.screen_place(0, west.then(Pose { pos: Vec3::new(0.5, 0.0, -1.3), rot: Quat::IDENTITY }));
    let mut s = Sim::complete(c);
    s.go(west);
    s.drag(SCREEN, west.offset(Vec3::new(0.0, 0.0, -1.3)).pos);
    let was = s.pose(SCREEN);
    s.wrist_key(west, RECENTER);
    assert!(same(s.pose(SCREEN), was));
}

#[test]
fn recentering_leaves_what_is_attached_alone() {
    let mut s = Sim::complete(two());
    s.toolbar(Action::ToggleSettings);
    s.settings(Action::Stay(Stays::Locked));
    s.put_down();
    let (at, other) = (s.pose(SCREEN), s.from(head(), SECOND));
    s.wrist_key(on_bed(), RECENTER);
    assert!(same(s.from(on_bed(), SECOND), other));
    s.devices = vec![device("left", Vec3::new(-0.2, 1.2, -0.3))];
    s.run(100);
    assert!(same(s.pose(SCREEN), at));
}

#[test]
fn showing_everything_again_recenters_only_when_told_to() {
    for on in [false, true] {
        let mut s = Sim::complete(Config { auto_recenter: on, ..two() });
        s.dashboard(Action::ToggleKeyboard);
        let all = [SCREEN, SECOND, KEYS];
        let was = all.map(|l| s.from(head(), l));
        let there = all.map(|l| s.pose(l));
        s.wrist_key(head(), HIDE_ALL);
        assert!(all.iter().all(|l| s.layer(*l).is_none()));
        s.go(on_bed());
        s.wrist_key(on_bed(), HIDE_ALL);
        for i in 0..3 {
            assert!(if on { same(s.from(on_bed(), all[i]), was[i]) } else { s.pose(all[i]) == there[i] });
        }
        assert_eq!(s.stage.config().auto_recenter, on);
    }
}

#[test]
fn a_keyboard_shown_again_is_where_it_was_left_unless_told_to_come() {
    for on in [false, true] {
        let mut s = Sim::complete(Config { auto_recenter: on, ..two() });
        s.dashboard(Action::ToggleKeyboard);
        let was = s.pose(KEYS);
        for body in [person(0.0, 1.6, 0.0, 180.0), on_bed(), person(4.0, 1.6, 3.0, 30.0)] {
            // With its own button.
            s.dashboard(Action::ToggleKeyboard);
            assert!(s.layer(KEYS).is_none());
            s.go(body);
            s.dashboard(Action::ToggleKeyboard);
            let near = s.pose(KEYS).pos.distance(body.pos) < 1.0;
            assert!(if on { near } else { s.pose(KEYS) == was }, "{on} {body:?}");
        }
    }
}

#[test]
fn a_closed_keyboard_comes_along_when_recentering() {
    let mut s = Sim::complete(two());
    s.dashboard(Action::ToggleKeyboard);
    let was = s.from(head(), KEYS);
    s.dashboard(Action::ToggleKeyboard);
    s.go(on_bed());
    s.wrist_key(on_bed(), RECENTER);
    s.dashboard(Action::ToggleKeyboard);
    assert!(same(s.from(on_bed(), KEYS), was));
    s.go(head());
    // However far it is, it can be fetched.
    s.dashboard(Action::BringHere);
    assert!(s.from(head(), KEYS).pos.length() < 1.0);
}

#[test]
fn a_screen_that_hides_itself_does_not_recenter() {
    let mut c = Config { auto_recenter: true, ..two() };
    c.screens[0].auto_hide = true;
    let mut s = Sim::complete(c);
    let was = s.pose(SCREEN);
    s.go(person(0.0, 1.6, 0.0, 170.0));
    assert!(s.layer(SCREEN).is_none());
    s.go(head());
    assert_eq!(s.pose(SCREEN), was);
    // Not a layout either: it says where things go.
    s.dashboard(Action::SaveLayout);
    s.dashboard(Action::Layout(0));
    s.dashboard(Action::ToggleHideAll);
    s.go(on_bed());
    s.dashboard(Action::Layout(0));
    assert_eq!(s.pose(SECOND).pos, s.stage.config().layouts[0].as_ref().unwrap()[1].place.unwrap().pos);
    let was = head().inverse().then(s.pose(SECOND));
    s.wrist_key(on_bed(), RECENTER);
    assert!(same(s.from(on_bed(), SECOND), was), "and can be brought along after");
}

#[test]
fn screens_from_an_older_version_can_be_recentered() {
    let mut c = Sim::with(two()).stage.config();
    c.screens.iter_mut().for_each(|s| s.home = None);
    let mut s = Sim::complete(c);
    let was = [SCREEN, SECOND].map(|l| s.from(head(), l));
    s.go(on_bed());
    s.wrist_key(on_bed(), RECENTER);
    assert!(same(s.from(on_bed(), SCREEN), was[0]) && same(s.from(on_bed(), SECOND), was[1]));
}

// Lumas.

const DOCK: Layer = Layer::Dock;

fn luma(title: &str) -> ScreenConfig {
    ScreenConfig { source: window(title), luma: true, width: 0.8, ..Default::default() }
}

fn lumas(n: usize) -> Config {
    Config { screens: ["Chat", "Music", "Notes", "Maps"][..n].iter().map(|t| luma(t)).collect(), ..Config::default() }
}

fn star(id: u64) -> Layer {
    Layer::Star(id)
}

impl Sim {
    /// Points the free hand at a star and pulls the trigger for some frames.
    fn poke(&mut self, id: u64, frames: usize) {
        self.look_at_wrist();
        self.aim_at(1, star(id), Vec2::splat(0.5), 1.0);
        self.hands[1].click = true;
        self.run(frames);
        self.hands[1].click = false;
        self.run(3);
    }

    /// Looks up from the wrist, with both hands down.
    fn look_ahead(&mut self) {
        self.head = Some(head());
        self.devices[0].pose = Some(Pose { pos: Vec3::new(-0.2, 0.9, -0.2), rot: Quat::IDENTITY });
        self.put_down();
        self.run(150);
    }

    fn turn(&mut self, left: f32) {
        self.head = Some(Pose { rot: Quat::from_rotation_y(left.to_radians()), ..head() });
    }

    /// Presses a button on the panel of windows.
    fn dock(&mut self, p: Press) {
        let r = self.stage.dock().unwrap().targets().into_iter().find(|t| t.0 == p).unwrap_or_else(|| panic!("no {p:?}")).1;
        let (w, h) = (dock::SIZE.0 as f32, dock::SIZE.1 as f32);
        self.aim_at(1, DOCK, Vec2::new((r.x + r.w / 2.0) / w, (r.y + r.h / 2.0) / h), h / w);
        self.click(1);
        self.run(20);
    }

    fn open_dock(&mut self) {
        self.look_at_wrist();
        self.aim_at(1, WRIST, Vec2::new(0.12, 0.595), self.aspect(WRIST));
        self.click(1);
        self.run(30);
    }
}

/// Degrees from where the head looks to a screen.
fn off(s: &Sim, id: u64) -> f32 {
    let h = s.head.unwrap();
    (h.rot * Vec3::NEG_Z).angle_between(s.pose(Layer::Screen(id)).pos - h.pos).to_degrees()
}

#[test]
fn a_star_opens_its_window_ahead_and_takes_it_back() {
    let mut s = Sim::complete(lumas(1));
    assert!(s.layer(SCREEN).is_none() && s.layer(star(1)).is_none(), "nothing in the way at the start");
    s.look_at_wrist();
    assert!(s.layer(star(1)).is_some());
    s.poke(1, 3);
    assert_eq!(s.pc.did, ["focus 1"]);
    s.run(8);
    assert!(s.layer(Layer::Cloud(0)).is_some(), "light flies along");
    s.look_ahead();
    assert!(off(&s, 1) < 6.0, "{}", off(&s, 1));
    assert!((s.layer(SCREEN).unwrap().width - 0.8).abs() < 0.01);
    assert!(s.layer(Layer::Cloud(0)).is_none());
    // It can be used like any other window, and has no toolbar.
    s.pc.did.clear();
    s.aim_at(1, SCREEN, Vec2::new(0.3, 0.4), 0.5625);
    s.click(1);
    assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
    assert!(s.pc.at.unwrap().1.distance(Vec2::new(0.3, 0.4)) < 0.02);
    assert!(s.layer(Layer::Toolbar).is_none() && s.layer(Layer::Grip).is_some());
    s.pc.did.clear();
    s.poke(1, 3);
    s.run(12);
    assert!(s.layer(Layer::Flare(0)).is_some(), "it bursts");
    s.run(150);
    assert!(s.layer(SCREEN).is_none() && s.layer(star(1)).is_some());
    assert_eq!(s.pc.did, ["unfocus None"]);
}

#[test]
fn a_luma_follows_the_view_with_some_leeway() {
    let mut s = Sim::complete(lumas(1));
    s.poke(1, 3);
    s.look_ahead();
    let start = s.pose(SCREEN).pos;
    s.turn(8.0);
    s.run(200);
    assert!(s.pose(SCREEN).pos.distance(start) < 0.01, "small looks around leave it alone");
    s.turn(80.0);
    let (mut last, mut fastest) = (s.pose(SCREEN).pos, 0.0f32);
    for _ in 0..300 {
        s.run(1);
        let now = s.pose(SCREEN).pos;
        fastest = fastest.max(now.distance(last) / DT);
        last = now;
    }
    assert!(off(&s, 1) < 4.0, "{}", off(&s, 1));
    assert!(fastest < 9.0, "{fastest} m/s is a jump");
    // A hand that uses it holds it still.
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    s.hands[1].click = true;
    s.run(3);
    let there = s.pose(SCREEN).pos;
    s.turn(140.0);
    s.run(60);
    assert!(s.pose(SCREEN).pos.distance(there) < 0.01);
}

#[test]
fn grabbing_a_luma_by_its_middle_or_its_bar_sends_it_home() {
    for bar in [false, true] {
        let mut s = Sim::complete(lumas(1));
        s.poke(1, 3);
        s.look_ahead();
        s.pc.did.clear();
        s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
        if bar {
            s.aim_at(1, Layer::Grip, Vec2::splat(0.5), s.aspect(Layer::Grip));
        }
        let hold = |s: &mut Sim, on| if bar { s.hands[1].click = on } else { s.hands[1].grab = on };
        let before = s.pose(SCREEN).pos;
        // A twitch only tugs at it.
        hold(&mut s, true);
        s.run(3);
        s.hands[1].aim.as_mut().unwrap().pos.y += 0.03;
        s.run(40);
        assert!(s.pose(SCREEN).pos.distance(before) > 0.005);
        hold(&mut s, false);
        s.run(60);
        assert!(s.pose(SCREEN).pos.distance(before) < 0.01, "back in its place");
        hold(&mut s, true);
        s.run(3);
        s.hands[1].aim.as_mut().unwrap().pos.y += 0.25;
        s.run(60);
        assert!(s.stage.lumas_out().is_empty(), "bar: {bar}");
        s.run(100);
        assert!(s.layer(SCREEN).is_none());
        assert_eq!(s.pc.did, ["unfocus None"], "the held trigger reaches nothing else");
    }
}

#[test]
fn resizing_a_luma_keeps_it_open() {
    let mut s = Sim::complete(lumas(1));
    s.poke(1, 3);
    s.look_ahead();
    s.aim_at(1, SCREEN, Vec2::new(0.8, 0.5), 0.5625);
    s.aim_at(0, SCREEN, Vec2::new(0.2, 0.5), 0.5625);
    s.hands.iter_mut().for_each(|h| h.grab = true);
    s.run(3);
    for _ in 0..30 {
        s.hands[0].aim.as_mut().unwrap().pos.x -= 0.01;
        s.hands[1].aim.as_mut().unwrap().pos.x += 0.01;
        s.run(1);
    }
    s.run(30);
    s.hands[0].grab = false;
    s.run(30);
    s.hands[1].grab = false;
    s.run(30);
    assert_eq!(s.stage.lumas_out(), [1]);
    let wide = s.stage.config().screens[0].width;
    assert!(wide > 1.0, "{wide}");
    // The stick does it too, while held.
    s.put_down();
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    s.hands[1].grab = true;
    s.run(3);
    s.hands[1].stick.x = -1.0;
    s.run(30);
    s.hands[1].stick.x = 0.0;
    s.run(5);
    assert_eq!(s.stage.lumas_out(), [1]);
    assert!(s.stage.config().screens[0].width < wide);
}

#[test]
fn several_lumas_make_room_for_each_other() {
    let mut s = Sim::complete(lumas(4));
    for id in 1..=4 {
        s.poke(id, 3);
        s.look_ahead();
        let mut spans: Vec<_> = s.stage.lumas_out().iter().map(|i| {
            let l = s.layer(Layer::Screen(*i)).unwrap();
            let at = l.pose.pos - head().pos;
            (at.x.atan2(-at.z), at.y, l.width / 2.0 / at.length(), l.width * 0.5625 / 2.0)
        }).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        for a in 0..spans.len() {
            for b in a + 1..spans.len() {
                let (p, q) = (spans[a], spans[b]);
                assert!((p.0 - q.0).abs() > (p.2 + q.2) * 0.95 || (p.1 - q.1).abs() > (p.3 + q.3) * 0.95, "{id} open: {spans:?}");
            }
        }
    }
    s.pc.did.clear();
    s.poke(2, 3);
    s.look_ahead();
    assert_eq!(s.pc.did, ["unfocus Some(4)"]);
    assert_eq!(s.stage.lumas_out().len(), 3);
}

#[test]
fn holding_the_trigger_on_a_star_opens_its_settings() {
    let mut s = Sim::complete(lumas(2));
    s.poke(2, 70);
    s.run(30);
    assert!(s.stage.lumas_out().is_empty() && s.pc.did.is_empty(), "it does not open as well");
    assert!(s.layer(Layer::Settings).is_some());
    // The panel is usable, moves by itself, and turns it back into a window.
    let before = s.pose(Layer::Settings).pos;
    s.aim_at(1, Layer::Settings, Vec2::new(0.5, 0.02), s.aspect(Layer::Settings));
    s.hands[1].grab = true;
    s.run(3);
    s.hands[1].aim.as_mut().unwrap().pos.y += 0.1;
    s.run(60);
    s.hands[1].grab = false;
    s.run(30);
    assert!(s.pose(Layer::Settings).pos.distance(before) > 0.05);
    let v = View { screen: luma("Music"), ..s.view() };
    let r = Settings.targets(&v).into_iter().find(|t| t.0 == Action::ToggleLuma).unwrap().1;
    let (w, h) = (Settings::SIZE.0 as f32, Settings::SIZE.1 as f32);
    s.aim_at(1, Layer::Settings, Vec2::new((r.x + r.w / 2.0) / w, (r.y + r.h / 2.0) / h), h / w);
    s.click(1);
    s.look_ahead();
    let now = s.stage.config().screens;
    assert_eq!((now[0].luma, now[1].luma), (true, false));
    assert!(s.layer(Layer::Screen(2)).is_some() && s.layer(star(2)).is_none());
}

#[test]
fn windows_are_made_assigned_and_removed_beside_the_menu() {
    let mut s = Sim::complete(Config::default());
    s.open_dock();
    assert!(s.layer(DOCK).is_some());
    // Opposite the stars, which are on the side away from the arm at first.
    let side = |s: &Sim| s.pose(WRIST).inverse().then(s.pose(DOCK)).pos.x;
    assert!(side(&s) > 0.0);
    s.dock(Press::Go(Page::Settings));
    s.dock(Press::Side(Side::Right));
    s.run(30);
    assert!(side(&s) < 0.0);
    s.dock(Press::Leeway(Leeway::Loosely));
    s.dock(Press::Show(Show::Subtle));
    let l = s.stage.config().lumas;
    assert_eq!((l.side, l.leeway, l.show), (Some(Side::Right), Leeway::Loosely, Show::Subtle));
    s.dock(Press::Go(Page::Windows));

    // A new one, straight into a star.
    s.dock(Press::Go(Page::Apps(None)));
    s.dock(Press::AsLuma(true));
    s.dock(Press::App(2));
    s.run(60);
    let c = s.stage.config().screens;
    assert_eq!((c.len(), c[1].luma, c[1].source.title()), (2, true, "Notes".into()));
    assert!(s.layer(star(2)).is_some() && s.layer(Layer::Screen(2)).is_none());
    // The one that was there becomes one too.
    s.dock(Press::Star(1));
    s.run(4);
    assert!(s.layer(Layer::Flare(0)).is_some() || s.layer(Layer::Cloud(0)).is_some());
    s.run(150);
    assert!(s.stage.config().screens[0].luma && s.layer(SCREEN).is_none() && s.layer(star(1)).is_some());
    // It gets another monitor.
    s.dock(Press::Go(Page::Apps(Some(1))));
    s.dock(Press::App(1));
    s.run(60);
    assert_eq!(s.stage.config().screens[0].source, Source::Monitor(1));
    let gone = s.stage.screens().next().unwrap().0;
    s.dock(Press::Remove(gone));
    s.run(30);
    assert_eq!(s.stage.config().screens.len(), 1);
    s.dock(Press::Close);
    s.run(30);
    assert!(s.layer(DOCK).is_none());
    s.open_dock();
    s.look_ahead();
    assert!(s.layer(DOCK).is_none(), "leaves with the menu");
}

/// Which screens can be seen.
fn seen(s: &Sim) -> Vec<u64> {
    let mut v: Vec<u64> = s.stage.layers().iter().filter_map(|l| match l.layer {
        Layer::Screen(id) if l.alpha > 0.9 => Some(id),
        _ => None,
    }).collect();
    v.sort();
    v
}

fn lumas_and_a_window() -> Sim {
    let mut c = lumas(2);
    c.screens.push(ScreenConfig::default());
    Sim::complete(c)
}

#[test]
fn lumas_and_windows_take_turns() {
    let mut s = lumas_and_a_window();
    assert_eq!(seen(&s), [3]);
    // The window makes way, and is back once the last Luma is home.
    s.poke(1, 3);
    s.look_ahead();
    assert_eq!(seen(&s), [1]);
    s.poke(2, 3);
    s.look_ahead();
    assert_eq!(seen(&s), [1, 2]);
    s.poke(1, 3);
    s.look_ahead();
    assert_eq!(seen(&s), [2]);
    s.aim_at(1, Layer::Screen(2), Vec2::splat(0.5), 0.5625);
    s.hands[1].grab = true;
    s.run(3);
    s.hands[1].aim.as_mut().unwrap().pos.y += 0.4;
    s.run(150);
    s.put_down();
    assert_eq!(seen(&s), [3]);
    // Showing the windows puts Lumas away, and hiding them leaves them there.
    s.poke(1, 3);
    s.look_ahead();
    s.dashboard(Action::ToggleHideAll);
    s.run(150);
    assert_eq!((seen(&s), s.stage.lumas_out().len()), (vec![3], 0));
    s.dashboard(Action::ToggleHideAll);
    s.run(60);
    assert_eq!((seen(&s), s.stage.lumas_out().len()), (vec![], 0));
    // Windows that were hidden before stay so.
    s.poke(1, 3);
    s.look_ahead();
    assert_eq!(seen(&s), [1]);
    s.poke(1, 3);
    s.look_ahead();
    assert!(seen(&s).is_empty());
    // A closed program puts its Luma away like a hand does.
    s.dashboard(Action::ToggleHideAll);
    s.poke(1, 3);
    s.look_ahead();
    s.pc.closed.push(1);
    s.run(400);
    assert_eq!(seen(&s), [3]);
}

#[test]
fn every_way_to_show_windows_puts_lumas_away() {
    for way in 0..4 {
        let mut s = lumas_and_a_window();
        s.dashboard(Action::ToggleKeyboard);
        s.poke(1, 3);
        s.look_ahead();
        assert!(s.layer(KEYS).is_some(), "there to type into the Luma");
        let mut now = vec![3];
        match way {
            0 => s.dashboard(Action::BringHere),
            1 => {
                s.look_at_wrist();
                s.aim_at(1, WRIST, Vec2::new(0.54, 0.595), s.aspect(WRIST));
                s.click(1);
            }
            2 => {
                s.open_dock();
                s.dock(Press::Star(2));
                now = vec![2, 3];
            }
            _ => {
                s.open_dock();
                s.dock(Press::Go(Page::Apps(None)));
                s.dock(Press::App(1));
                now = vec![3, 4];
            }
        }
        s.look_ahead();
        assert_eq!((seen(&s), s.stage.lumas_out().len()), (now, 0), "way {way}");
    }
    // A new Luma is no reason to.
    let mut s = lumas_and_a_window();
    s.poke(1, 3);
    s.open_dock();
    s.dock(Press::Go(Page::Apps(None)));
    s.dock(Press::AsLuma(true));
    s.dock(Press::App(1));
    s.look_ahead();
    assert_eq!(seen(&s), [1]);
}

#[test]
fn stars_and_the_panel_go_around_the_menu_without_touching() {
    for n in [1usize, 4, 7] {
        for side in Side::ALL {
            let mut c = Config { screens: (0..n).map(|i| luma(&format!("App {i}"))).collect(), ..Config::default() };
            c.lumas.side = Some(side);
            let mut s = Sim::complete(c);
            s.open_dock();
            s.run(20);
            let menu = s.pose(WRIST).inverse();
            // The menu's own unit: its picture is 908 wide.
            let unit = s.layer(WRIST).unwrap().width / 908.0;
            let at = |l: Layer| menu.then(s.pose(l)).pos / unit;
            let stars: Vec<Vec3> = (1..=n as u64).map(|i| at(star(i))).collect();
            let dock = at(DOCK).x;
            for (i, p) in stars.iter().enumerate() {
                match side {
                    Side::Left => assert!(p.x < -470.0 && dock > 440.0, "{p}"),
                    Side::Right => assert!(p.x > 470.0 && dock < -440.0, "{p}"),
                    Side::Top => assert!(p.y > 370.0 && p.x.abs() < 440.0 && dock.abs() > 440.0, "{p}"),
                }
                assert!(stars[i + 1..].iter().all(|q| p.truncate().distance(q.truncate()) > 80.0), "{stars:?}");
            }
            // Each can still be pressed, the outer ones too.
            s.aim_at(1, star(n as u64), Vec2::splat(0.5), 1.0);
            s.click(1);
            assert_eq!(s.stage.lumas_out(), [n as u64], "{side:?} {n}");
        }
    }
}

#[test]
fn a_luma_hangs_as_far_off_as_it_is_big_and_keeps_its_size() {
    let mut s = Sim::complete(lumas(2));
    let far = |s: &Sim, id: u64| s.pose(Layer::Screen(id)).pos.distance(head().pos);
    s.poke(1, 3);
    s.look_ahead();
    let near = far(&s, 1);
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    s.hands[1].grab = true;
    s.run(3);
    s.hands[1].stick.x = 1.0;
    s.run(70);
    s.hands[1].stick.x = 0.0;
    s.run(30);
    let wide = s.stage.config().screens[0].width;
    assert!(wide > 1.2, "{wide}");
    assert!((far(&s, 1) - near).abs() < 0.03, "stays while it is held");
    s.hands[1].grab = false;
    s.run(5);
    assert!(far(&s, 1) < near + 0.2, "glides");
    s.run(150);
    assert!(far(&s, 1) > near + 0.25 && s.stage.lumas_out() == [1]);
    s.put_down();
    // Beside a smaller one it stays further off.
    s.poke(2, 3);
    s.look_ahead();
    assert!(far(&s, 1) > far(&s, 2) + 0.25);
    // The size is there again after a trip home, a restart and another app.
    s.poke(1, 3);
    s.look_ahead();
    s.poke(1, 3);
    s.look_ahead();
    assert_eq!(s.stage.config().screens[0].width, wide);
    let saved = serde_json::to_string(&s.stage.config()).unwrap();
    let mut s = Sim::complete(serde_json::from_str(&saved).unwrap());
    s.pc.sources = vec![window("Chat"), Source::Monitor(1)];
    s.open_dock();
    let width = |s: &Sim| s.stage.config().screens[0].width;
    s.dock(Press::Go(Page::Apps(Some(1))));
    s.dock(Press::App(1));
    s.run(30);
    assert_ne!(width(&s), wide);
    let id = s.stage.screens().nth(1).unwrap().0;
    s.dock(Press::Remove(id));
    let id = s.stage.screens().next().unwrap().0;
    s.dock(Press::Remove(id));
    // Even one that was removed and made anew.
    s.dock(Press::Go(Page::Apps(None)));
    s.dock(Press::AsLuma(true));
    s.dock(Press::App(0));
    s.run(30);
    assert!(s.stage.config().screens[0].luma);
    assert!((width(&s) - wide).abs() < 1e-3, "{}", width(&s));
}

/// A Luma that hangs open, held in its middle by the right hand.
fn holding(tug: f32) -> Sim {
    let mut c = lumas(1);
    c.lumas.tug = tug;
    let mut s = Sim::complete(c);
    s.poke(1, 3);
    s.look_ahead();
    s.aim_at(1, SCREEN, Vec2::splat(0.5), 0.5625);
    s.hands[1].grab = true;
    s.run(10);
    s
}

/// Moves the hand up by so many metres over some frames.
fn lift(s: &mut Sim, metres: f32, frames: usize) {
    for _ in 0..frames {
        s.hands[1].aim.as_mut().unwrap().pos.y += metres / frames as f32;
        s.run(1);
    }
}

#[test]
fn how_far_a_luma_can_be_moved_is_up_to_the_person() {
    // Slowly: it stays up to the distance that is set, and goes past it.
    for (tug, stays, goes) in [(0.05, 0.03, 0.07), (0.13, 0.1, 0.16), (0.6, 0.5, 0.7)] {
        for (way, there) in [(stays, true), (goes, false)] {
            let mut s = holding(tug);
            lift(&mut s, way, 200);
            s.run(30);
            assert_eq!(s.stage.lumas_out().len() == 1, there, "{way} of {tug}, held");
            s.hands[1].grab = false;
            s.run(60);
            assert_eq!(s.stage.lumas_out().len() == 1, there, "{way} of {tug}, let go");
        }
    }
    // A throw needs less way, but not none.
    for (way, frames, there) in [(0.3, 8, false), (0.3, 90, true), (0.04, 8, true)] {
        let mut s = holding(0.6);
        lift(&mut s, way, frames);
        assert_eq!(s.stage.lumas_out(), [1], "still in the hand");
        s.hands[1].grab = false;
        s.run(60);
        assert_eq!(s.stage.lumas_out().len() == 1, there, "{way} in {frames} frames");
        s.run(120);
        assert_eq!(s.layer(SCREEN).is_some(), there);
    }
    // Turned on the spot, about its own middle.
    for (tug, there) in [(0.13, false), (0.6, true)] {
        let mut s = holding(tug);
        let middle = s.pose(SCREEN).pos;
        let turn = Quat::from_rotation_z(50f32.to_radians());
        for i in 1..=60 {
            let part = Quat::IDENTITY.slerp(turn, 1.0 / 60.0);
            let a = s.hands[1].aim.unwrap();
            s.hands[1].aim = Some(Pose { pos: middle + part * (a.pos - middle), rot: part * a.rot });
            s.run(i % 2);
        }
        assert_eq!(s.stage.lumas_out().len() == 1, there, "turned, {tug}");
    }
}

#[test]
fn the_distance_is_set_with_a_slider() {
    let mut s = Sim::complete(lumas(1));
    assert_eq!(s.stage.config().lumas.tug, 0.13);
    s.open_dock();
    s.dock(Press::Go(Page::Settings));
    let r = s.stage.dock().unwrap().targets().into_iter().find(|t| t.0 == Press::Tug).unwrap().1;
    let (w, h) = (dock::SIZE.0 as f32, dock::SIZE.1 as f32);
    let spot = |x: f32| Vec2::new((r.x + r.w * x) / w, (r.y + r.h / 2.0) / h);
    s.aim_at(1, DOCK, spot(0.3), h / w);
    s.hands[1].click = true;
    s.run(3);
    s.aim_at(1, DOCK, spot(0.98), h / w);
    let far = s.stage.config().lumas.tug;
    assert!(far > 0.95, "{far}");
    s.aim_at(1, DOCK, spot(0.02), h / w);
    s.hands[1].click = false;
    s.run(3);
    let near = s.stage.config().lumas.tug;
    assert!(near < 0.06, "{near}");
    s.aim_at(1, DOCK, spot(0.6), h / w);
    assert_eq!(s.stage.config().lumas.tug, near, "let go of");
}

#[test]
fn lumas_get_along_with_recentering_and_restarts() {
    let mut s = lumas_and_a_window();
    s.dashboard(Action::ToggleLockAll);
    let c = s.stage.config();
    assert!(!c.screens[0].locked && c.screens[2].locked && c.screens[0].place.is_none());
    let again = Sim::complete(serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap());
    assert!(again.stage.lumas_out().is_empty() && seen(&again) == [3]);
    // Everything makes way for the SteamVR dashboard, and is back after it.
    s.poke(1, 3);
    s.look_ahead();
    s.dashboard = true;
    s.run(60);
    assert!(s.layer(SCREEN).is_none() && s.layer(star(1)).is_none());
    s.dashboard = false;
    s.run(60);
    assert_eq!(seen(&s), [1]);
    // Its program is closed: the star stays, and does nothing until it is back.
    s.pc.closed.push(1);
    s.run(300);
    s.poke(1, 3);
    s.run(30);
    assert!(s.stage.lumas_out().is_empty() && s.layer(star(1)).is_some());
    s.pc.closed.clear();
    s.poke(1, 3);
    assert_eq!(s.stage.lumas_out(), [1]);
}

#[test]
fn without_animation_nothing_flies() {
    let mut c = lumas(1);
    c.lumas.show = Show::None;
    let mut s = Sim::complete(c);
    s.look_at_wrist();
    s.aim_at(1, star(1), Vec2::splat(0.5), 1.0);
    for _ in 0..4 {
        s.click(1);
        for _ in 0..40 {
            s.run(1);
            assert!(!s.stage.layers().iter().any(|l| matches!(l.layer, Layer::Cloud(_) | Layer::Flare(_))));
        }
    }
    assert!(s.stage.lumas_out().is_empty());
}

#[test]
fn a_smoothed_pointer_shakes_less_and_clicks_where_its_dot_is() {
    let shaking = |smoothing: f32| {
        let mut s = Sim::with(Config { pointer_smoothing: smoothing, ..Config::default() });
        let screen = s.layer(SCREEN).unwrap();
        s.aim(1, screen.pose.pos);
        s.run(60);
        let mut most = 0.0f32;
        for i in 0..90 {
            // 4 mm to each side, 8 times a second.
            s.aim(1, screen.pose.offset(Vec3::X * 0.004 * (i as f32 * DT * 8.0 * 6.283).sin()).pos);
            s.run(1);
            let (_, uv) = s.pc.at.unwrap();
            let dot = screen.pose.inverse().then(s.pose(Layer::Dot(1))).pos.x / screen.width + 0.5;
            assert!((dot - uv.x).abs() < 1e-3, "{dot} {uv}");
            most = most.max((uv.x - 0.5).abs() * screen.width);
        }
        // Off to a corner, and a click soon after.
        s.aim(1, screen.pose.offset(Vec3::new(0.5, 0.2, 0.0)).pos);
        s.run(9);
        s.click(1);
        let at = s.pc.at.unwrap().1 * screen.width;
        assert_eq!(s.pc.did, ["Left down 1", "Left up 1"]);
        (most, at)
    };
    let ((off, there), (on, near)) = (shaking(0.0), shaking(1.0));
    assert!(near.distance(there) < 0.01, "{near} {there}");
    assert!(off > 0.0038 && on < off / 4.0, "{off} {on}");
}

#[test]
fn the_slider_on_the_wrist_menu_smooths_the_pointer() {
    let mut s = Sim::complete(two());
    s.devices = vec![device("left", head().pos), device("right", head().pos)];
    s.look_at_wrist_from(head());
    let spot = |s: &Sim, x: f32, y: f32| {
        let w = s.layer(WRIST).unwrap();
        let at = w.pose.offset(Vec3::new((x - 0.5) * w.width, (0.5 - y) * w.width * s.aspect(WRIST), 0.0)).pos;
        let pos = head().then(Pose { pos: Vec3::new(0.2, -0.2, -0.05), rot: Quat::IDENTITY }).pos;
        Some(Pose { pos, rot: Quat::from_rotation_arc(Vec3::NEG_Z, (at - pos).normalize()) })
    };
    // In the picture of the settings, which is 1362 wide and 1083 high.
    let at = |x: f32, y: f32| (x / 1362.0, y / 1083.0);
    let (x, y) = at(1175.0, 102.0);
    s.hands[1].aim = spot(&s, x, y);
    s.run(20);
    s.click(1);
    let (x, y) = at(1050.0, 527.0);
    s.hands[1].aim = spot(&s, x, y);
    s.run(20);
    s.hands[1].click = true;
    s.run(5);
    let some = s.stage.config().pointer_smoothing;
    assert!(some > 0.2 && some < 0.8, "{some}");
    let (x, y) = at(1300.0, 527.0);
    s.hands[1].aim = spot(&s, x, y);
    s.run(60);
    s.hands[1].click = false;
    s.run(5);
    assert_eq!(s.stage.config().pointer_smoothing, 1.0);
}
