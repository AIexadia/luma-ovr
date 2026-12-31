//! Lumas on the stage: the stars beside the wrist menu, their windows in the
//! view, the light that goes back and forth, and the panel of windows.

use super::*;
use crate::luma::{arrange, middle, Cloud, End, Flight, Gaze, Seat, Show, Side, Slot, AWAY};
use crate::ui::dock::{App, Dock, Page, Press, Window};
use crate::ui::star::{self, Icon, Look, Star as Picture};
use crate::ui::wrist::{EDGES, UNITS};

/// Seconds a trigger is held on a star to open its settings, and before the ring
/// that shows it begins to close.
const HOLD: f32 = 0.55;
const RING: f32 = 0.14;
/// Seconds without a picture until a program counts as closed.
const GONE: f32 = 2.0;
/// Seconds a star that has just come home shows, if the menu does not.
const GLOW: f32 = 1.3;
/// Stars in units of the wrist menu's design: how wide, and from one to the next.
const STAR: f32 = 108.0;
const STEP: f32 = 114.0;
/// How many fit beside the menu in one column, and how tall the menu is.
const COLUMN: usize = 4;
const TALL: f32 = 493.0;
/// Pixels of the panel in one of those units.
const DENSE: f32 = 1.5;
/// How far the panel is turned towards the face.
const TURNED: f32 = 0.26;
/// Flights at a time.
const FLIGHTS: usize = 3;
/// Degrees from the middle of the view to the wrist menu within which someone is
/// looking at that, and not for their Lumas.
const GLANCING: f32 = 36.0;
/// A quick throw counts as this many seconds more of the same movement, if it is
/// at least this fast, in metres a second.
const THROW: f32 = 0.2;
const QUICK: f32 = 0.8;
/// How large new ones are, in square metres.
pub(super) const AREA: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Step {
    #[default]
    Home,
    /// Flying out, for how long.
    Opening(f32),
    Open,
    /// Turning into light.
    Bursting(f32),
}

/// What one Luma is doing.
#[derive(Default)]
pub(super) struct Star {
    step: Step,
    show: Show,
    /// Where it burst, and how wide and solid it was.
    left: Option<(Pose, f32, f32)>,
    seat: Option<Seat>,
    /// Where the hand first had it, and how far it has been pulled.
    held: Option<Pose>,
    tug: Vec3,
    /// Where the hand had it last, and how fast that moves.
    last: Vec3,
    speed: Vec3,
    /// It was resized in this grip, so letting go is not a throw.
    resized: bool,
    /// The hand pulled it off its place.
    pulled: bool,
    /// How far the star has appeared, how far it is raised by a pointer, and
    /// what is left of the kick from its light coming home.
    lit: f32,
    raised: f32,
    kick: f32,
    /// Seconds it still shows by itself.
    glow: f32,
    /// Seconds without a picture.
    asleep: f32,
    icon: Option<Icon>,
    drawn: Option<Picture>,
}

impl Star {
    /// A star that is there from the start.
    pub(super) fn settled() -> Star {
        Star { lit: 1.0, ..Star::default() }
    }

    /// Its window can be seen and used.
    pub(super) fn here(&self) -> bool {
        matches!(self.step, Step::Open) || matches!(self.step, Step::Opening(t) if t > self.show.plan().open * 0.6)
    }

    /// How far this one has to be moved to go home, if `tug` is set. The same
    /// movement of the hand carries what hangs further off further.
    fn far(&self, tug: f32) -> f32 {
        tug * self.seat.map_or(1.0, |t| (t.slot().away / AWAY).max(1.0))
    }

    pub(super) fn out(&self) -> bool {
        matches!(self.step, Step::Open | Step::Opening(_))
    }
}

/// Where the wrist menu is.
#[derive(Clone, Copy, Debug)]
struct Board {
    at: Pose,
    /// Metres in a unit of its design.
    unit: f32,
    alpha: f32,
    hand: usize,
}

struct Flying {
    /// The Luma whose star it is.
    id: u64,
    slot: usize,
    flight: Flight,
    /// Where the window is, or was.
    window: End,
    cloud: Option<(Pose, Vec2)>,
}

#[derive(Default)]
pub(super) struct Sky {
    /// Open ones in their order in the view, and the latest at the end.
    open: Vec<u64>,
    recent: Vec<u64>,
    /// Where they hang, and how far the group reaches.
    slots: (Vec<Slot>, Vec2),
    /// The windows are only hidden until the last Luma is home.
    pub(super) aside: bool,
    gaze: Option<Gaze>,
    board: Option<Board>,
    flights: Vec<Flying>,
    flares: [Option<Theme>; FLIGHTS],
    clock: f32,
    pub(super) settings_at: Option<Placement>,
    pub(super) dock: Fade,
    page: Page,
    /// The first row of the list that shows.
    first: usize,
    as_luma: bool,
    view: Option<Dock>,
    dock_drawn: Option<Dock>,
    tip: Fade,
    tip_at: Option<u64>,
    tip_drawn: Option<(String, &'static str, Theme)>,
}

impl Stage {
    fn board(&mut self) -> Option<Board> {
        let w = self.widgets.iter_mut().find(|w| w.name() == "wrist")?;
        let (hand, width) = (w.worn_on()?, w.width());
        let alpha = if w.pose().is_some() { w.opacity() } else { 0.0 };
        let at = w.placement()?.pose()?;
        seen(&self.devices)(["left", "right"][hand])?;
        Some(Board { at, unit: width / UNITS, alpha, hand })
    }

    /// Where the star of a Luma is, and how wide.
    fn star_at(&self, id: u64) -> Option<End> {
        let b = self.sky.board?;
        let all = || self.screens.iter().filter(|s| s.c.luma);
        let (n, i) = (all().count(), all().position(|s| s.id == id)?);
        let side = self.star_side();
        // On top in one row. Beside the menu from its top down, and in a second
        // column further out when that is full.
        let (length, line) = if side == Side::Top { (2.0 * EDGES.0, n) } else { (TALL, n.min(COLUMN.max(n.div_ceil(2)))) };
        let step = STEP.min(length / line as f32);
        let small = step / STEP;
        let (column, i) = (i / line, i % line);
        let here = line.min(n - column * line);
        let along = (i as f32 - (here as f32 - 1.0) / 2.0) * step;
        let bow = 14.0 * (1.0 - (2.0 * along / length).powi(2));
        let out = 8.0 + STAR / 2.0 * small + column as f32 * step + bow;
        let i = i as f32;
        let bob = if self.config.lumas.show == Show::None { 0.0 } else { 2.2 * (self.sky.clock * 1.3 + i * 1.7).sin() };
        let at = match side {
            Side::Top => Vec3::new(along, EDGES.1 + out + bob, 24.0),
            Side::Left => Vec3::new(-EDGES.0 - out, EDGES.1 - TALL / 2.0 - along + bob, 24.0),
            Side::Right => Vec3::new(EDGES.0 + out, EDGES.1 - TALL / 2.0 - along + bob, 24.0),
        };
        Some(End { pose: b.at.offset(at * b.unit), size: Vec2::splat(STAR * small * b.unit) })
    }

    /// The star's picture has some glow around it.
    pub(super) fn star_shape(&self, id: u64) -> Option<(Pose, Vec2)> {
        let e = self.star_at(id)?;
        let s = &self.screen(id)?.star;
        // Swings in a little past its size.
        let k = s.lit - 1.0;
        let grown = (1.0 + 2.4 * k * k * k + 1.4 * k * k) * (1.0 + 0.16 * soft(s.raised) + 0.38 * s.kick * s.kick);
        let wide = e.size.x / star::WIDE * grown;
        Some((e.pose.offset(Vec3::Y * wide * star::LOW), Vec2::splat(wide)))
    }

    fn star_alpha(&self, s: &Screen) -> f32 {
        let menu = self.sky.board.map_or(0.0, |b| b.alpha);
        (s.star.lit * 3.0).min(1.0) * menu.max((s.star.glow * 4.0).min(1.0))
    }

    /// Whether a star can be pressed.
    pub(super) fn star_shows(&self, id: u64) -> bool {
        self.screen(id).is_some_and(|s| s.c.luma && self.star_alpha(s) > 0.5) && self.sky.board.is_some_and(|b| b.alpha > 0.5)
    }

    /// The side of the menu that is away from the arm it is on.
    fn away_side(&self) -> Side {
        if self.sky.board.is_some_and(|b| b.hand == 1) { Side::Right } else { Side::Left }
    }

    fn star_side(&self) -> Side {
        self.config.lumas.side.unwrap_or(self.away_side())
    }

    /// The panel keeps clear of the stars.
    fn dock_side(&self) -> Side {
        match self.star_side() {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => self.away_side(),
        }
    }

    pub(super) fn dock_shape(&self) -> Option<(Pose, Vec2)> {
        let b = self.sky.board.filter(|b| b.alpha > 0.0)?;
        let size = Vec2::new(dock::SIZE.0 as f32, dock::SIZE.1 as f32) / DENSE;
        let side = if self.dock_side() == Side::Left { -1.0 } else { 1.0 };
        let slid = 0.8 + 0.2 * soft(self.sky.dock.amount);
        let hinge = b.at.offset(Vec3::new(side * (EDGES.0 - 2.0) * slid, EDGES.1 + 14.0 / DENSE - size.y / 2.0, 0.0) * b.unit);
        let turned = hinge.then(Pose { pos: Vec3::ZERO, rot: Quat::from_rotation_y(-side * TURNED) });
        Some((turned.offset(Vec3::X * side * size.x / 2.0 * b.unit), size * b.unit))
    }

    /// A hand uses something beside the wrist menu, which must not leave then.
    pub(super) fn beside_menu(&self) -> bool {
        self.hands.iter().any(|h| matches!(h.over, Some((Thing::Star(_) | Thing::Dock, _))) || matches!(h.held, Held::Star { .. }))
    }

    /// The screen that the settings are about, if they can be open for it.
    pub(super) fn tuned(&self) -> Option<&Screen> {
        self.focus.and_then(|id| self.screen(id)).filter(|s| s.c.luma).or_else(|| self.focused())
    }

    /// Not in the room now: hidden like all others, or in its star.
    pub(super) fn stowed(&self, s: &Screen) -> bool {
        if s.c.luma { !s.star.here() } else { self.hidden }
    }

    // What people do with them.

    pub(super) fn press_star(&mut self, id: u64, pc: &mut dyn Desktop) {
        match self.screen(id).map(|s| s.star.out()) {
            Some(true) => self.send_home(id, self.config.lumas.show, pc),
            Some(false) => self.open_luma(id, self.config.lumas.show, true, pc),
            None => {}
        }
    }

    /// Holds the trigger on a star. True once that opened its settings.
    pub(super) fn hold_star(&mut self, id: u64, time: f32) -> bool {
        if time < HOLD {
            return false;
        }
        if self.settings.open && self.focus == Some(id) {
            self.settings.open = false;
            return true;
        }
        self.set_focus(id);
        self.settings.open = true;
        // Beside the place of the window, on the side of the free hand.
        let side = if self.sky.board.is_some_and(|b| b.hand == 1) { 1.0 } else { -1.0 };
        let turn = Quat::from_rotation_y(side * 0.6) * Quat::from_rotation_x(-0.2);
        let at = self.here().then(Pose { pos: turn * Vec3::NEG_Z * 1.0, rot: turn });
        let mut p = Placement::new(Some(at), Anchor::Room);
        p.home = Some(self.here());
        self.sky.settings_at = Some(p);
        true
    }

    pub(super) fn open_luma(&mut self, id: u64, show: Show, focus: bool, pc: &mut dyn Desktop) {
        if self.sky.open.contains(&id) || self.screen(id).is_none_or(|s| !s.live) {
            return;
        }
        if self.sky.open.is_empty() {
            // Whoever presses a star looks at their wrist, and up again next.
            let mut gaze = Gaze::at(if self.glancing() { self.here() } else { self.head });
            gaze.call();
            self.sky.gaze = Some(gaze);
        }
        // Windows and Lumas take turns.
        if !std::mem::replace(&mut self.hidden, true) {
            self.sky.aside = true;
            self.picker.open = false;
        }
        self.sky.open.insert(middle(self.sky.open.len()), id);
        self.sky.recent.push(id);
        let Some(s) = self.screen_mut(id) else { return };
        s.star = Star { step: Step::Opening(0.0), show, seat: None, held: None, tug: Vec3::ZERO, resized: false, pulled: false, ..std::mem::take(&mut s.star) };
        self.fly(id, show, None);
        if focus {
            pc.focus(id);
        }
    }

    pub(super) fn send_home(&mut self, id: u64, show: Show, pc: &mut dyn Desktop) {
        if !self.sky.open.contains(&id) {
            return;
        }
        self.sky.open.retain(|o| *o != id);
        self.sky.recent.retain(|o| *o != id);
        self.burst(id, show, pc);
        pc.unfocus(self.sky.recent.last().copied());
    }

    /// Turns a window into light, wherever it is now.
    fn burst(&mut self, id: u64, show: Show, pc: &mut dyn Desktop) {
        for i in 0..2 {
            let holds = match self.hands[i].held {
                Held::Carry { thing, .. } => thing == Thing::Screen(id),
                Held::Mouse { screen, .. } | Held::Wait { screen, .. } | Held::Pinch { screen, .. } => screen == id,
                _ => false,
            };
            if holds {
                self.let_go(i, pc);
                // What is still pressed must not take hold of what is behind.
                self.hands[i].fresh.arrive();
                self.hands[i].last = HandInput { aim: self.hands[i].last.aim, ..HandInput::default() };
                pc.buzz(i, 0.6);
            }
        }
        let Some(s) = self.screen_mut(id) else { return };
        let left = s.at.pose().map(|p| (p, s.wide(), s.fade)).filter(|_| s.fade > 0.0);
        s.star = Star { step: Step::Bursting(0.0), show, left, held: None, ..std::mem::take(&mut s.star) };
        if let Some((pose, wide, _)) = left {
            let window = End { pose, size: Vec2::new(wide, wide * s.aspect) };
            self.fly(id, show, Some(window));
        }
    }

    /// Sends sparks from a window to a star, or out of the star.
    fn fly(&mut self, id: u64, show: Show, from: Option<End>) {
        self.sky.flights.retain(|f| f.id != id);
        let free = (0..FLIGHTS).find(|n| self.sky.flights.iter().all(|f| f.slot != *n));
        let (Some(slot), Some(star)) = (free, self.star_at(id)) else { return };
        let plan = show.plan();
        if plan.motes == 0 {
            return;
        }
        let theme = self.config.theme;
        if plan.flare > 0.0 && from.is_some() && self.sky.flares[slot] != Some(theme) {
            self.sky.flares[slot] = Some(theme);
            self.pictures.push((Layer::Flare(slot), star::flare(&theme)));
        }
        let seed = id * 31 + (self.sky.clock * 90.0) as u64;
        let flight = Flight::new(plan, from.is_some(), seed);
        self.sky.flights.push(Flying { id, slot, flight, window: from.unwrap_or(star), cloud: None });
    }

    pub(super) fn toggle_luma(&mut self, id: u64, pc: &mut dyn Desktop) {
        let Some(i) = self.screens.iter().position(|s| s.id == id) else { return };
        if self.screens[i].c.luma {
            self.settings.open &= self.focus != Some(id);
            let was = self.sky.open.contains(&id);
            self.sky.open.retain(|o| *o != id);
            self.sky.recent.retain(|o| *o != id);
            let s = &mut self.screens[i];
            s.turn_into(false, &[]);
            self.fetch(i);
            self.screens[i].fade = 0.0;
            if was {
                pc.unfocus(self.sky.recent.last().copied());
            }
            // It is a window to be seen now.
            self.show_windows(pc);
        } else {
            let show = self.config.lumas.show;
            let seen = self.shape(Thing::Screen(id)).is_some() && self.screens[i].fade > 0.0;
            // First the light, as it needs to know how large the window was.
            self.screens[i].c.luma = true;
            self.burst(id, if seen { show } else { Show::None }, pc);
            self.screens[i].c.luma = false;
            self.screens[i].turn_into(true, &self.config.luma_widths);
            // The place for its star is only known now.
            if let Some((pose, wide, _)) = self.screens[i].star.left {
                let size = Vec2::new(wide, wide * self.screens[i].aspect);
                self.fly(id, show, Some(End { pose, size }));
            }
        }
        self.changed();
    }

    pub(super) fn remove_screen(&mut self, id: u64, pc: &mut dyn Desktop) {
        if self.focus == Some(id) {
            self.settings.open = false;
            self.focus = None;
        }
        let was = self.sky.open.contains(&id);
        // Its size outlives it, should the same program become one again.
        if let Some(i) = self.screens.iter().position(|s| s.id == id) {
            if !self.screens[i].fit {
                self.screens[i].c.remember_width();
            }
            self.config.keep_luma_widths(&self.screens[i].c);
        }
        self.screens.retain(|s| s.id != id);
        self.tidy_sky();
        if was {
            pc.unfocus(self.sky.recent.last().copied());
        }
    }

    /// Forgets those that are no more.
    pub(super) fn tidy_sky(&mut self) {
        let there: Vec<u64> = self.screens.iter().filter(|s| s.c.luma).map(|s| s.id).collect();
        let sky = &mut self.sky;
        for list in [&mut sky.open, &mut sky.recent] {
            list.retain(|id| there.contains(id));
        }
        sky.flights.retain(|f| there.contains(&f.id));
        if sky.open.is_empty() && std::mem::take(&mut sky.aside) {
            self.hidden = false;
        }
    }

    /// Shows all ordinary windows. They and Lumas take turns, so those go home.
    pub(super) fn show_windows(&mut self, pc: &mut dyn Desktop) {
        self.sky.aside = false;
        if std::mem::take(&mut self.hidden) && self.config.auto_recenter {
            self.recenter();
        }
        for id in self.sky.open.clone() {
            self.send_home(id, self.config.lumas.show, pc);
        }
    }

    /// A hand moves an open one to `to`. It gives a little, and then goes home.
    pub(super) fn pull(&mut self, id: u64, to: Pose, factor: f32) {
        let (set, dt) = (self.config.lumas, self.dt);
        let Some(s) = self.screen_mut(id) else { return };
        if factor != 1.0 {
            s.c.width = (s.c.width * factor).clamp(MIN_WIDTH, MAX_WIDTH);
            s.star.held = None;
        }
        if s.star.held.is_none() {
            (s.star.last, s.star.speed) = (to.pos, Vec3::ZERO);
        }
        let from = *s.star.held.get_or_insert(to);
        if dt > 0.0 {
            let now = (to.pos - s.star.last) / dt;
            s.star.speed = s.star.speed.lerp(now, 1.0 - (-dt / 0.04).exp());
            s.star.last = to.pos;
        }
        let by = to.pos - from.pos;
        s.star.tug = by * 0.6;
        s.star.pulled |= !s.star.resized && (by.length() > s.star.far(set.tug) || from.rot.angle_between(to.rot).to_degrees() > set.twist());
    }

    /// Both hands stretch it, which is not a throw however far they go.
    pub(super) fn stretched(&mut self, id: u64) {
        if let Some(s) = self.screen_mut(id) {
            (s.star.held, s.star.resized, s.star.tug) = (None, true, Vec3::ZERO);
        }
    }

    /// The middle of the view is on the wrist menu.
    fn glancing(&self) -> bool {
        let look = self.head.rot * Vec3::NEG_Z;
        self.sky.board.is_some_and(|b| b.alpha > 0.3 && look.angle_between(b.at.pos - self.head.pos).to_degrees() < GLANCING)
    }

    // The frame.

    pub(super) fn tick_lumas(&mut self, pc: &mut dyn Desktop) {
        let dt = self.dt;
        self.sky.clock = (self.sky.clock + dt) % 3600.0;
        self.sky.board = self.board();
        self.tidy_sky();
        for s in self.screens.iter_mut().filter(|s| s.c.luma) {
            s.star.asleep = if s.live { 0.0 } else { s.star.asleep + dt };
            s.star.icon = pc.icon(&s.c.source);
        }
        let ended: Vec<_> = self.screens.iter().filter(|s| s.c.luma && s.star.out()).filter_map(|s| {
            if s.star.pulled { Some((s.id, self.config.lumas.show)) } else { (s.star.asleep > GONE).then_some((s.id, Show::None)) }
        }).collect();
        for (id, show) in ended {
            self.send_home(id, show, pc);
        }
        self.arrange_lumas();
        self.move_lumas(pc);
        self.move_sparks();
        self.tick_dock(pc);
        self.tick_tip();
    }

    fn arrange_lumas(&mut self) {
        if self.sky.open.is_empty() {
            self.sky.gaze = None;
            return;
        }
        let sizes: Vec<Vec2> = self.sky.open.iter().filter_map(|id| self.screen(*id)).map(Screen::whole).collect();
        let used = |id: u64| self.sky.open.contains(&id);
        // While a hand resizes one, all stay where they are.
        let busy = self.hands.iter().any(|h| match h.held {
            Held::Carry { thing: Thing::Screen(id), .. } => used(id),
            Held::Slider(_) => self.focus.is_some_and(used),
            _ => false,
        });
        if !busy || self.sky.slots.0.len() != sizes.len() {
            self.sky.slots = arrange(&sizes);
        }
        let (slots, mut half) = self.sky.slots.clone();
        let hold = self.hands.iter().any(|h| match h.held {
            Held::Carry { thing: Thing::Screen(id), .. } => used(id),
            Held::Mouse { screen, .. } | Held::Wait { screen, .. } | Held::Pinch { screen, .. } => used(screen),
            _ => false,
        });
        // It should not run away from someone who points at it.
        if self.hands.iter().any(|h| matches!(h.over, Some((Thing::Screen(id), _)) if used(id))) {
            half += 14.0;
        }
        let still = hold || self.glancing();
        let (head, leeway, dt) = (self.head, self.config.lumas.leeway, self.dt);
        if let Some(g) = &mut self.sky.gaze {
            g.follow(head, leeway, half, still, dt);
        }
        for (id, slot) in self.sky.open.clone().into_iter().zip(slots) {
            if let Some(s) = self.screen_mut(id) {
                s.star.seat.get_or_insert_with(|| Seat::new(slot)).go(slot, dt);
            }
        }
    }

    fn move_lumas(&mut self, pc: &mut dyn Desktop) {
        let dt = self.dt;
        let view = self.sky.gaze.as_ref().map(Gaze::pose);
        let tug = self.config.lumas.tug;
        let ids: Vec<u64> = self.screens.iter().filter(|s| s.c.luma).map(|s| s.id).collect();
        for id in ids {
            let star = self.star_at(id);
            let hovered = self.hands.iter().any(|h| matches!(h.over, Some((Thing::Star(o), _)) if o == id));
            let held = self.hands.iter().any(|h| matches!(h.held, Held::Carry { thing: Thing::Screen(o), .. } if o == id));
            let menu = self.sky.board;
            let Some(s) = self.screen_mut(id) else { continue };
            let plan = s.star.show.plan();
            let slot = s.star.seat.map_or(Slot::MIDDLE, |t| t.slot());
            let place = view.map(|v| slot.pose(v));
            if !held {
                // Let go of in a throw, it goes on by itself.
                let thrown = s.star.held.is_some_and(|from| {
                    let far = s.star.far(tug);
                    let quick = s.star.speed.length() > QUICK * far / tug;
                    !s.star.resized && quick && (s.star.last + s.star.speed * THROW).distance(from.pos) > far
                });
                if !thrown {
                    s.star.tug *= (-dt / 0.09).exp();
                }
                (s.star.held, s.star.resized, s.star.pulled) = (None, false, thrown);
            }
            let mut home = true;
            match (s.star.step, place) {
                (Step::Opening(t), Some(to)) => {
                    let t = t + dt;
                    let k = plan.opened(t);
                    let from = star.filter(|_| plan.motes > 0).unwrap_or(End { pose: to, size: Vec2::splat(s.c.width * slot.scale * if plan.motes > 0 { 0.4 } else { 1.0 }) });
                    let rise = Vec3::Y * 0.06 * (std::f32::consts::PI * k.clamp(0.0, 1.0)).sin();
                    let pose = Pose { pos: from.pose.pos.lerp(to.pos, k) + rise, rot: from.pose.rot.slerp(to.rot, k.clamp(0.0, 1.0)).normalize() };
                    let wide = from.size.x + (s.c.width * slot.scale - from.size.x) * k;
                    s.at.put(pose);
                    s.grown = wide.max(0.01) / s.c.width;
                    s.fade = (t / plan.open * if plan.motes > 0 { 4.0 } else { 1.0 }).min(1.0);
                    s.star.step = if t < plan.open { Step::Opening(t) } else { Step::Open };
                    home = false;
                }
                (Step::Open, Some(to)) => {
                    s.at.put(Pose { pos: to.pos + s.star.tug, ..to });
                    s.grown = slot.scale;
                    s.fade = if s.live { (s.fade + dt / 0.16).min(1.0) } else { (s.fade - dt / 0.16).max(0.0) };
                    home = false;
                }
                (Step::Bursting(t), _) => {
                    let t = t + dt;
                    if let Some((pose, wide, solid)) = s.star.left {
                        let (width, alpha) = plan.burst(t);
                        s.at.put(pose);
                        (s.grown, s.fade) = (width * wide / s.c.width, alpha * solid);
                    }
                    let left = s.star.left.is_some();
                    home = !left || t >= plan.arrives() - 0.06;
                    s.star.step = if home && (!left || t >= plan.arrives()) { Step::Home } else { Step::Bursting(t) };
                    if s.star.step == Step::Home && left && plan.motes > 0 {
                        (s.star.kick, s.star.glow) = (if plan.flare > 0.0 { 1.0 } else { 0.5 }, GLOW);
                        if let Some(b) = menu {
                            pc.buzz(b.hand, 0.2 + 0.4 * plan.flare);
                        }
                    }
                }
                _ => {
                    // Without a view it has no place to be.
                    s.star.step = Step::Home;
                    s.at = Placement::new(None, Anchor::Room);
                    (s.grown, s.fade, s.star.left, s.star.seat) = (1.0, 0.0, None, None);
                }
            }
            let up = |v: &mut f32, on: bool, time: f32| *v = (*v + (if on { dt } else { -dt }) / time).clamp(0.0, 1.0);
            // It only has to form once. Later its shell waits for the light.
            let form = home || s.star.lit > 0.9;
            up(&mut s.star.lit, form, 0.24);
            up(&mut s.star.raised, hovered, 0.12);
            up(&mut s.star.kick, false, 0.4);
            s.star.glow = (s.star.glow - dt).max(0.0);
        }
    }

    fn move_sparks(&mut self) {
        let mut flights = std::mem::take(&mut self.sky.flights);
        let theme = self.config.theme;
        flights.retain_mut(|f| {
            f.flight.time += self.dt;
            let Some(star) = self.star_at(f.id).filter(|_| !f.flight.over()) else { return false };
            if let Some((place, s)) = self.sky.gaze.as_ref().zip(self.screen(f.id)).filter(|_| !f.flight.home) {
                let slot = s.star.seat.map_or(Slot::MIDDLE, |t| t.slot());
                f.window = End { pose: slot.pose(place.pose()), size: s.whole() * slot.scale };
            }
            let sparks: Vec<_> = f.flight.sparks(f.window, star).collect();
            f.cloud = Cloud::seen(self.head, &sparks).map(|c| {
                self.pictures.push((Layer::Cloud(f.slot), star::cloud(&c, &theme)));
                (c.pose, c.size)
            });
            true
        });
        self.sky.flights = flights;
    }

    // The panel of windows.

    pub(super) fn toggle_dock(&mut self) {
        self.sky.dock.open = !self.sky.dock.open;
        (self.sky.page, self.sky.first) = (Page::Windows, 0);
    }

    pub(super) fn press_dock(&mut self, p: Press, pc: &mut dyn Desktop) {
        match p {
            Press::Close => self.sky.dock.open = false,
            Press::Go(page) => {
                (self.sky.page, self.sky.first) = (page, 0);
                if let Page::Apps(_) = page {
                    self.choices = pc.choices();
                    self.picker.open = false;
                }
            }
            Press::Turn(down) => {
                let by = if self.sky.page == Page::Windows { dock::WINDOWS } else { dock::APPS };
                self.sky.first = if down { self.sky.first + by } else { self.sky.first.saturating_sub(by) };
            }
            Press::Star(id) => self.toggle_luma(id, pc),
            Press::Remove(id) => {
                self.remove_screen(id, pc);
                self.changed();
            }
            Press::App(n) => {
                let Page::Apps(of) = self.sky.page else { return };
                self.replacing = of;
                let luma = of.is_none() && self.sky.as_luma;
                if let Some(id) = self.pick(n, luma, pc).filter(|_| luma) {
                    if self.screen(id).is_some_and(|s| !s.c.luma) {
                        self.toggle_luma(id, pc);
                    }
                }
                (self.sky.page, self.sky.first) = (Page::Windows, 0);
                self.changed();
            }
            Press::AsLuma(on) => self.sky.as_luma = on,
            Press::Side(s) => {
                let was = self.dock_side();
                self.config.lumas.side = Some(s);
                if self.dock_side() != was {
                    // It comes in anew on its other side.
                    self.sky.dock.amount = 0.0;
                }
            }
            // It is dragged, not pressed.
            Press::Tug => return,
            Press::Leeway(l) => self.config.lumas.leeway = l,
            Press::Show(s) => {
                self.config.lumas.show = s;
                // Shows what that looks like, on a star that is home.
                let star = self.screens.iter().find(|o| o.c.luma && o.star.step == Step::Home).map(|o| o.id);
                if let (Some(id), Some((pose, size))) = (star, self.dock_shape()) {
                    self.fly(id, s, Some(End { pose, size: size * 0.6 }));
                }
            }
        }
        if !matches!(p, Press::Close | Press::Go(_) | Press::Turn(_) | Press::AsLuma(_)) {
            self.changed();
        }
    }

    fn tick_dock(&mut self, pc: &mut dyn Desktop) {
        if self.sky.board.is_none_or(|b| b.alpha == 0.0) {
            self.sky.dock = Fade::default();
        }
        ease(&mut self.sky.dock.amount, self.sky.dock.open, self.dt);
        if !self.sky.dock.open {
            self.sky.view = None;
            return;
        }
        let page = self.sky.page;
        let (all, each) = match page {
            Page::Windows => (self.screens.len(), dock::WINDOWS),
            Page::Apps(_) => (self.choices.len(), dock::APPS),
            Page::Settings => (0, 1),
        };
        // The last page may have lost its last row.
        self.sky.first = self.sky.first.min(all.saturating_sub(1) / each * each);
        let first = self.sky.first;
        let windows = self.screens.iter().skip(first).take(if page == Page::Windows { each } else { 0 }).map(|s| Window {
            id: s.id,
            title: pc.name(s.id).unwrap_or_else(|| s.c.source.title()),
            icon: pc.icon(&s.c.source),
            monitor: matches!(s.c.source, Source::Monitor(_)),
            luma: s.c.luma,
            out: s.star.out(),
            asleep: waiting(s) && !s.fit,
        });
        let windows = windows.collect();
        let apps = self.choices.iter().skip(first).take(if matches!(page, Page::Apps(_)) { each } else { 0 }).map(|(s, detail)| App {
            title: s.title(),
            detail: detail.clone(),
            icon: pc.icon(s),
            monitor: matches!(s, Source::Monitor(_)),
            used: self.screens.iter().any(|o| o.c.source.same(s)),
        });
        self.sky.view = Some(Dock {
            theme: self.config.theme,
            page,
            windows,
            first,
            apps: apps.collect(),
            above: first > 0,
            below: all > first + each && page != Page::Settings,
            as_luma: self.sky.as_luma,
            lumas: self.config.lumas,
            side: self.star_side(),
            hover: [None; 2],
            pressed: [None; 2],
        });
    }

    pub(super) fn slide_tug(&mut self, hit: Hit) {
        self.config.lumas.set_tug_knob(dock::slide(hit.uv.x * dock::SIZE.0 as f32));
        self.changed();
    }

    pub(super) fn dock_hit(&self, uv: Vec2) -> Option<Action> {
        let at = uv * Vec2::new(dock::SIZE.0 as f32, dock::SIZE.1 as f32);
        self.sky.view.as_ref()?.hit(at.x, at.y).map(Action::Dock)
    }

    fn tick_tip(&mut self) {
        let over = self.hands.iter().find_map(|h| match h.over {
            Some((Thing::Star(id), _)) => Some(id),
            _ => None,
        });
        self.sky.tip.open = over.is_some();
        self.sky.tip_at = over.or(self.sky.tip_at);
        ease(&mut self.sky.tip.amount, self.sky.tip.open, self.dt);
    }

    // Drawing.

    pub(super) fn draw_lumas(&mut self, pc: &dyn Desktop) {
        let theme = self.config.theme;
        if let Some(mut now) = self.sky.view.clone() {
            let touch = self.touch(Thing::Dock);
            let press = |a: Option<Action>| match a {
                Some(Action::Dock(p)) => Some(p),
                _ => None,
            };
            (now.hover, now.pressed) = (touch.hover.map(press), touch.pressed.map(press));
            if self.sky.dock_drawn.as_ref() != Some(&now) {
                self.pictures.push((Layer::Dock, now.draw()));
                self.sky.dock_drawn = Some(now);
            }
        }
        let ring = |id: u64| self.hands.iter().find_map(|h| match h.held {
            Held::Star { screen, time } if screen == id => Some((((time - RING) / (HOLD - RING)).clamp(0.0, 1.0) * 24.0) as u8),
            _ => None,
        });
        let mut new = Vec::new();
        for (i, s) in self.screens.iter().enumerate().filter(|(_, s)| s.c.luma && self.star_alpha(s) > 0.0) {
            let look = match s.star.step {
                _ if s.star.asleep > GONE => Look::Asleep,
                Step::Home => Look::Home,
                Step::Bursting(_) if s.star.left.is_none() || s.star.lit < 0.9 => Look::Home,
                _ => Look::Out,
            };
            let name = if s.star.icon.is_some() { String::new() } else { s.c.source.title() };
            let now = Picture { theme, icon: s.star.icon.clone(), name, monitor: matches!(s.c.source, Source::Monitor(_)), look, ring: ring(s.id).unwrap_or(0) };
            if s.star.drawn.as_ref() != Some(&now) {
                new.push((i, now));
            }
        }
        // One a frame, as they add up. The others can wait for the next.
        if let Some((i, now)) = new.into_iter().next() {
            self.pictures.push((Layer::Star(self.screens[i].id), now.draw()));
            self.screens[i].star.drawn = Some(now);
        }
        if let Some(s) = self.sky.tip_at.filter(|_| self.sky.tip.open).and_then(|id| self.screen(id)) {
            let hint = match s.star.step {
                _ if s.star.asleep > GONE => "Not open on your PC",
                Step::Open | Step::Opening(_) => "Press to send it back, hold for settings",
                _ => "Press to open, hold for settings",
            };
            let now = (pc.name(s.id).unwrap_or_else(|| s.c.source.title()), hint, theme);
            if self.sky.tip_drawn.as_ref() != Some(&now) {
                self.pictures.push((Layer::Tip, star::tip(&now.0, now.1, &theme)));
                self.sky.tip_drawn = Some(now);
            }
        }
    }

    /// What of theirs belongs to the wrist menu, and the light in the room.
    pub(super) fn sky_layers(&self) -> (Vec<Shown>, Vec<Shown>) {
        let shown = |layer, pose, width, alpha| Shown { layer, pose, width, height: None, curve: 0.0, alpha, sort: 0 };
        let (mut menu, mut light) = (Vec::new(), Vec::new());
        let board = self.sky.board.map_or(0.0, |b| b.alpha);
        if let Some((pose, size)) = self.dock_shape().filter(|_| self.sky.dock.amount > 0.0 && self.sky.dock_drawn.is_some()) {
            menu.push(shown(Layer::Dock, pose, size.x, self.sky.dock.amount * board));
        }
        for s in self.screens.iter().filter(|s| s.c.luma && s.star.drawn.is_some()) {
            let alpha = self.star_alpha(s);
            if let Some((pose, size)) = self.star_shape(s.id).filter(|_| alpha > 0.0 && s.star.lit > 0.0) {
                menu.push(shown(Layer::Star(s.id), pose, size.x.max(0.001), alpha));
            }
        }
        if let Some((b, star)) = self.sky.tip_at.filter(|_| self.sky.tip.amount > 0.0 && self.sky.tip_drawn.is_some()).and_then(|id| self.sky.board.zip(self.star_at(id))) {
            let width = star::TIP.0 as f32 / DENSE * 0.95 * b.unit;
            let tall = width * star::TIP.1 as f32 / star::TIP.0 as f32;
            // Away from the menu and from the other stars.
            let reach = self.sky.tip_drawn.as_ref().map_or(0.0, |t| star::tip_wide(&t.0, t.1)) / star::TIP.0 as f32 * width / 2.0;
            let out = match self.star_side() {
                Side::Top => Vec3::Y * (star.size.x * 0.62 + tall / 2.0),
                Side::Left => Vec3::NEG_X * (star.size.x * 0.66 + reach),
                Side::Right => Vec3::X * (star.size.x * 0.66 + reach),
            };
            let pose = star.pose.offset(out + Vec3::Z * 0.004);
            menu.push(shown(Layer::Tip, pose, width, soft(self.sky.tip.amount) * board));
        }
        for f in &self.sky.flights {
            let burst = self.screen(f.id).and_then(|s| Some((s.star.left?, s.star.show.plan(), matches!(s.star.step, Step::Bursting(_)))));
            if let Some(((pose, wide, solid), plan, true)) = burst.filter(|_| f.flight.home) {
                if let Some((size, bright, turn)) = plan.flash(f.flight.time) {
                    let ahead = (self.head.pos - pose.pos).normalize_or(Vec3::Z) * 0.03;
                    let at = Pose { pos: pose.pos + ahead, rot: pose.rot * Quat::from_rotation_z(turn) };
                    light.push(shown(Layer::Flare(f.slot), at, wide * size, bright * solid));
                }
            }
            if let Some((pose, size)) = f.cloud {
                light.push(Shown { height: Some(size.y), ..shown(Layer::Cloud(f.slot), pose, size.x, 1.0) });
            }
        }
        (menu, light)
    }

    /// The open ones, from left to right.
    pub fn lumas_out(&self) -> &[u64] {
        &self.sky.open
    }

    /// What the panel of windows shows.
    pub fn dock(&self) -> Option<&Dock> {
        self.sky.view.as_ref()
    }
}

impl Screen {
    /// Its size without what it is doing right now.
    fn whole(&self) -> Vec2 {
        Vec2::new(self.c.width, self.c.width * self.aspect)
    }

    /// Makes a Luma of it, or an ordinary window.
    fn turn_into(&mut self, luma: bool, known: &[(String, f32)]) {
        // One that never got a picture has no size of its own yet.
        if !self.fit {
            self.c.remember_width();
        }
        self.c.luma = luma;
        self.c.learn(known);
        let source = self.c.source.clone();
        self.fit = !self.c.show(source);
        (self.c.anchor, self.c.locked) = (Anchor::Room, false);
        (self.c.place, self.c.home) = (None, None);
        if !luma {
            self.star = Star::default();
            self.at = Placement::new(None, Anchor::Room);
        }
        (self.grown, self.away) = (1.0, false);
    }
}

fn soft(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}
