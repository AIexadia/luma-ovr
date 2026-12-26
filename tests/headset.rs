//! Runs the whole app with a pretend headset, controllers and PC.

use glam::{Quat, Vec2, Vec3};
use tiny_skia::Pixmap;
use vr_overlay::config::{Config, ScreenConfig, Source};
use vr_overlay::place::{Anchor, Placement};
use vr_overlay::space::Pose;
use vr_overlay::stage::*;
use vr_overlay::ui::{Action, Dashboard, Panel, Picker, Settings, Stays, Toolbar, View};
use vr_overlay::widget::*;

const DT: f32 = 1.0 / 90.0;
const SCREEN: Layer = Layer::Screen(1);

#[derive(Default)]
struct Pc {
    sources: Vec<Source>,
    /// Screens with no picture.
    closed: Vec<u64>,
    did: Vec<String>,
    at: Option<(u64, Vec2)>,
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
    fn wheel(&mut self, screen: u64, amount: i32, sideways: bool) {
        self.did.push(format!("wheel {screen} {} {sideways}", amount.signum()));
    }
    fn char(&mut self, c: char, _: Mods) {
        self.did.push(format!("type {c}"));
    }
    fn key(&mut self, k: Key, _: Mods) {
        self.did.push(format!("key {k:?}"));
    }
    fn buzz(&mut self, _: usize, _: f32) {}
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
}

fn head() -> Pose {
    Pose { pos: Vec3::new(0.0, 1.6, 0.0), rot: Quat::IDENTITY }
}

fn window(title: &str) -> Source {
    Source::Window { exe: "app.exe".into(), class: "App".into(), title: title.into() }
}

fn device(id: &str, at: Vec3) -> Device {
    let pose = Some(Pose { pos: at, rot: Quat::IDENTITY });
    Device { id: id.into(), label: id.into(), pose, battery: None, charging: false }
}

impl Sim {
    fn with(config: Config) -> Sim {
        let events = std::rc::Rc::default();
        let keyboard = Keyboard { at: Placement::new(None, Anchor::Room), open: false, events: std::rc::Rc::clone(&events) };
        let mut s = Sim {
            stage: Stage::new(config, vec![Box::new(keyboard)], false),
            pc: Pc { sources: vec![Source::Monitor(0), Source::Monitor(1), window("Notes")], ..Pc::default() },
            head: Some(head()),
            hands: Default::default(),
            devices: vec![device("left", Vec3::new(-0.2, 1.2, -0.3)), device("right", Vec3::new(0.2, 1.2, -0.3))],
            dashboard: false,
            tab: Vec::new(),
            events,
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
                tab: std::mem::take(&mut self.tab),
            };
            self.stage.tick(frame, &mut self.pc);
            self.stage.pictures();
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
        let choice = |s: &Source| vr_overlay::ui::Choice { title: s.title(), detail: String::new(), monitor: false, used: false };
        View { choices: self.pc.sources.iter().map(choice).collect(), stays, ..View::default() }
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
    assert!(s.pose(SCREEN).pos.distance(Vec3::new(0.0, 1.6, -1.4)) < 1e-3);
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
fn an_attached_screen_goes_with_the_hand_and_one_that_follows_lags() {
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
    assert!((s.pose(SCREEN).pos.x - here.x - 0.38).abs() < 0.01);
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
