//! Settings, kept in one file next to the app.

use crate::luma::Lumas;
use crate::place::Anchor;
use crate::space::Pose;
use crate::ui::Theme;
use crate::widget::{Bars, Edge};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

pub const MIN_WIDTH: f32 = 0.2;
pub const MAX_WIDTH: f32 = 6.0;
/// The most the screen can wrap around, as a share of a full circle.
pub const MAX_CURVE: f32 = 0.3;
pub const MIN_OPACITY: f32 = 0.1;
/// Widths the slider covers. Each bit of travel grows the screen by the same share.
const SLIDER_WIDTHS: (f32, f32) = (0.4, 4.0);
pub const LAYOUTS: usize = 3;
/// For how many things a screen remembers its size.
const WIDTHS: usize = 40;
/// Sets their names apart for Lumas.
const LUMA: &str = " (luma)";

/// The settings that have a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Size,
    Curve,
    Opacity,
}

/// What a screen shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    /// Counted from the left.
    Monitor(usize),
    /// Windows forgets its handles between runs, so a window is found again by
    /// its program and kind, and by its title if there are several.
    Window { exe: String, class: String, title: String },
}

impl Source {
    pub fn title(&self) -> String {
        match self {
            Source::Monitor(n) => format!("Desktop {}", n + 1),
            Source::Window { title, exe, .. } if title.is_empty() => exe.clone(),
            Source::Window { title, .. } => title.clone(),
        }
    }

    /// A name for the program, which stays the same whatever it shows.
    pub fn program(&self) -> String {
        self.key()
    }

    /// The same monitor or window, even if its title has changed since.
    pub fn same(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Monitor(a), Source::Monitor(b)) => a == b,
            (Source::Window { .. }, Source::Window { .. }) => self == other,
            _ => false,
        }
    }

    /// What its size is remembered by. Titles change with every chat or page,
    /// so all windows of a program count as one.
    fn key(&self) -> String {
        match self {
            Source::Monitor(n) => format!("monitor {n}"),
            // Windows shows all apps from its store through this one program.
            Source::Window { exe, title, .. } if exe.eq_ignore_ascii_case("ApplicationFrameHost.exe") => title.clone(),
            Source::Window { exe, .. } => exe.to_lowercase(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenConfig {
    pub source: Source,
    pub width: f32,
    /// How wide it last was with other things on it, the latest at the end.
    pub widths: Vec<(String, f32)>,
    pub curve: f32,
    pub opacity: f32,
    /// Most pictures a second. 0 means as many as there are.
    pub fps: u32,
    pub locked: bool,
    /// Line up with other screens and stand upright while being placed.
    pub snap: bool,
    /// Take only a few pictures a second while the screen is out of view.
    pub save_power: bool,
    /// Fade away while the head is turned elsewhere.
    pub auto_hide: bool,
    /// Keep the toolbar away until a hand points just below the screen.
    pub hide_bar: bool,
    /// The game keeps its buttons while a hand points at the screen.
    pub passthrough: bool,
    /// Nor does the screen itself take any notice. Never without the above.
    pub block_input: bool,
    /// Where the drag bar is. None goes by the general setting.
    pub bar_edge: Option<Edge>,
    /// Where the screen was left, in room coordinates.
    pub place: Option<Pose>,
    /// Where the person was when that was the right place for it.
    pub home: Option<Pose>,
    pub anchor: Anchor,
    /// It lives as a star on the wrist menu and opens in the view.
    pub luma: bool,
}

impl Default for ScreenConfig {
    fn default() -> Self {
        ScreenConfig {
            source: Source::Monitor(0),
            width: 1.6,
            widths: Vec::new(),
            curve: 0.11,
            opacity: 1.0,
            fps: 60,
            locked: false,
            snap: false,
            save_power: true,
            auto_hide: false,
            hide_bar: false,
            passthrough: false,
            block_input: false,
            bar_edge: None,
            place: None,
            home: None,
            anchor: Anchor::Room,
            luma: false,
        }
    }
}

fn within(v: f32, lo: f32, hi: f32, or: f32) -> f32 {
    if v.is_finite() { v.clamp(lo, hi) } else { or }
}

impl ScreenConfig {
    fn checked(mut self) -> ScreenConfig {
        self.width = within(self.width, MIN_WIDTH, MAX_WIDTH, 1.6);
        self.widths.retain(|(_, w)| w.is_finite());
        self.widths.iter_mut().for_each(|(_, w)| *w = w.clamp(MIN_WIDTH, MAX_WIDTH));
        self.curve = within(self.curve, 0.0, MAX_CURVE, 0.11);
        self.opacity = within(self.opacity, MIN_OPACITY, 1.0, 1.0);
        self.passthrough |= self.block_input;
        self.place = self.place.filter(|p| p.is_sane());
        self.home = self.home.filter(|p| p.is_sane()).map(Pose::level);
        if self.luma {
            (self.anchor, self.place, self.home) = (Anchor::Room, None, None);
        }
        if let Anchor::Locked { offset, .. } | Anchor::Follow { offset, .. } = &self.anchor {
            if !offset.is_sane() {
                self.anchor = Anchor::Room;
            }
        }
        self
    }

    /// What its size is remembered by. One that hangs in the view has another
    /// than one that stands in the room.
    fn key(&self) -> String {
        self.source.key() + if self.luma { LUMA } else { "" }
    }

    /// Notes how wide it is for what it shows now.
    pub fn remember_width(&mut self) {
        let key = self.key();
        self.widths.retain(|(k, _)| *k != key);
        self.widths.push((key, self.width));
        let old = self.widths.len().saturating_sub(WIDTHS);
        self.widths.drain(..old);
    }

    /// Takes over widths for what it does not know yet.
    pub fn learn(&mut self, known: &[(String, f32)]) {
        let new: Vec<_> = known.iter().filter(|(k, _)| self.widths.iter().all(|(o, _)| o != k)).cloned().collect();
        self.widths.extend(new.into_iter().filter(|(_, w)| w.is_finite()).map(|(k, w)| (k, w.clamp(MIN_WIDTH, MAX_WIDTH))));
    }

    /// Shows something else, as wide as that last was here. False if it never
    /// was here.
    pub fn show(&mut self, source: Source) -> bool {
        self.source = source;
        let key = self.key();
        let known = self.widths.iter().find(|(k, _)| *k == key).map(|(_, w)| *w);
        self.width = known.unwrap_or(self.width);
        known.is_some()
    }

    /// Where a slider sits for this setting, 0 to 1.
    pub fn knob(&self, k: Knob) -> f32 {
        match k {
            Knob::Size => (self.width / SLIDER_WIDTHS.0).log(SLIDER_WIDTHS.1 / SLIDER_WIDTHS.0),
            Knob::Curve => self.curve / MAX_CURVE,
            Knob::Opacity => (self.opacity - MIN_OPACITY) / (1.0 - MIN_OPACITY),
        }
        .clamp(0.0, 1.0)
    }

    pub fn set_knob(&mut self, k: Knob, t: f32) {
        let t = t.clamp(0.0, 1.0);
        match k {
            Knob::Size => self.width = SLIDER_WIDTHS.0 * (SLIDER_WIDTHS.1 / SLIDER_WIDTHS.0).powf(t),
            // Easy to get back to exactly flat or fully solid.
            Knob::Curve => self.curve = if t < 0.03 { 0.0 } else { t * MAX_CURVE },
            Knob::Opacity => self.opacity = if t > 0.98 { 1.0 } else { MIN_OPACITY + t * (1.0 - MIN_OPACITY) },
        }
    }

}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: Theme,
    /// The last theme that was mixed by hand.
    pub own_theme: Option<Theme>,
    /// Get new versions without asking.
    pub auto_update: bool,
    /// How hard to squeeze an Index controller to grab, 0 to 1.
    pub grip_force: f32,
    /// Seconds a carried screen trails behind the hand. 0 follows exactly.
    pub glide: f32,
    /// How much shaking is taken out of where the hands point, 0 to 1.
    pub pointer_smoothing: f32,
    /// Show the bar that drags the wrist menu.
    pub wrist_bar: bool,
    /// Show the bars that drag screens, the keyboard and other menus.
    pub window_bars: bool,
    /// Where those bars are, unless a window has its own choice.
    pub bar_edge: Edge,
    /// Bring the screens around to the person whenever they are shown again
    /// after everything was hidden.
    pub auto_recenter: bool,
    pub lumas: Lumas,
    /// How wide removed Lumas were, by what they showed.
    pub luma_widths: Vec<(String, f32)>,
    /// Open a picture frame when both hands make the framing gesture.
    pub photo_gesture: bool,
    /// Take pictures from the left eye instead of the right.
    pub photo_left_eye: bool,
    /// Put every picture on the clipboard as well.
    pub photo_copy: bool,
    /// Where pictures go. Empty means "Luma OVR" in the Pictures folder.
    pub photo_folder: String,
    pub screens: Vec<ScreenConfig>,
    pub layouts: Vec<Option<Vec<ScreenConfig>>>,
    /// The keyboard's and wrist menu's own settings, by name.
    pub widgets: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            theme: Theme::default(),
            own_theme: None,
            auto_update: true,
            grip_force: 0.7,
            glide: 0.16,
            pointer_smoothing: 0.0,
            wrist_bar: true,
            window_bars: true,
            bar_edge: Edge::Bottom,
            auto_recenter: false,
            lumas: Lumas::default(),
            luma_widths: Vec::new(),
            photo_gesture: true,
            photo_left_eye: false,
            photo_copy: true,
            photo_folder: String::new(),
            screens: vec![ScreenConfig::default()],
            layouts: vec![None; LAYOUTS],
            widgets: Map::new(),
        }
    }
}

impl Config {
    /// Keeps the sizes of a Luma that is about to go.
    pub fn keep_luma_widths(&mut self, c: &ScreenConfig) {
        let of = c.widths.iter().filter(|(k, _)| k.ends_with(LUMA));
        for (k, w) in of {
            self.luma_widths.retain(|(o, _)| o != k);
            self.luma_widths.push((k.clone(), *w));
        }
        let old = self.luma_widths.len().saturating_sub(WIDTHS);
        self.luma_widths.drain(..old);
    }

    pub fn bars(&self) -> Bars {
        Bars { edge: self.bar_edge, wrist: self.wrist_bar, windows: self.window_bars }
    }

    /// Reads the file. A missing or damaged one gives the defaults, never an
    /// error, and one damaged part does not cost the rest.
    pub fn load(path: &Path) -> Config {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let all: Value = serde_json::from_str(&text).unwrap_or_default();
        let fresh = Config::default();
        let get = |k: &str| all.get(k).cloned().unwrap_or_default();
        let screens = |v: Value| -> Option<Vec<ScreenConfig>> {
            let list = v.as_array()?;
            Some(list.iter().filter_map(|s| ScreenConfig::deserialize(s).ok()).map(ScreenConfig::checked).collect())
        };
        // Before there were several screens, the only one was kept at the top.
        let first = || {
            let mut s = ScreenConfig::deserialize(&all).unwrap_or_default();
            s.source = Source::Monitor(get("monitor").as_u64().unwrap_or(0) as usize);
            vec![s.checked()]
        };
        let mut layouts: Vec<_> = get("layouts").as_array().into_iter().flatten().map(|l| screens(l.clone())).collect();
        layouts.resize(LAYOUTS, None);
        // Before there were themes, only the accent could be chosen.
        let accent = || Theme { accent: serde_json::from_value(get("accent")).unwrap_or(fresh.theme.accent), ..fresh.theme };
        let theme = |k: &str| get(k).as_object().and_then(|t| Theme::deserialize(t).ok()).map(Theme::checked);
        let now = theme("theme").unwrap_or_else(|| accent().checked());
        Config {
            theme: now,
            own_theme: theme("own_theme").or(now.ready().is_none().then_some(now)),
            auto_update: get("auto_update").as_bool().unwrap_or(fresh.auto_update),
            grip_force: within(get("grip_force").as_f64().map_or(f32::NAN, |v| v as f32), 0.05, 0.95, fresh.grip_force),
            glide: within(get("glide").as_f64().map_or(f32::NAN, |v| v as f32), 0.0, 1.0, fresh.glide),
            pointer_smoothing: within(get("pointer_smoothing").as_f64().map_or(f32::NAN, |v| v as f32), 0.0, 1.0, fresh.pointer_smoothing),
            wrist_bar: get("wrist_bar").as_bool().unwrap_or(fresh.wrist_bar),
            window_bars: get("window_bars").as_bool().unwrap_or(fresh.window_bars),
            bar_edge: serde_json::from_value(get("bar_edge")).unwrap_or(fresh.bar_edge),
            auto_recenter: get("auto_recenter").as_bool().unwrap_or(fresh.auto_recenter),
            lumas: serde_json::from_value::<Lumas>(get("lumas")).unwrap_or_default().checked(),
            luma_widths: serde_json::from_value(get("luma_widths")).unwrap_or_default(),
            photo_gesture: get("photo_gesture").as_bool().unwrap_or(fresh.photo_gesture),
            photo_left_eye: get("photo_left_eye").as_bool().unwrap_or(fresh.photo_left_eye),
            photo_copy: get("photo_copy").as_bool().unwrap_or(fresh.photo_copy),
            photo_folder: get("photo_folder").as_str().map(String::from).unwrap_or_default(),
            screens: screens(get("screens")).unwrap_or_else(first),
            layouts,
            widgets: get("widgets").as_object().cloned().unwrap_or_default(),
        }
    }

    /// Writes to a second file first, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_read_back_what_they_set() {
        let mut c = ScreenConfig::default();
        for k in [Knob::Size, Knob::Curve, Knob::Opacity] {
            for t in [0.0, 0.3, 0.75, 1.0] {
                c.set_knob(k, t);
                assert!((c.knob(k) - t).abs() < 1e-4, "{k:?} {t}");
            }
        }
        c.set_knob(Knob::Curve, 0.02);
        assert_eq!(c.curve, 0.0);
    }

    #[test]
    fn a_program_is_known_again_by_its_name_and_old_sizes_make_room() {
        let window = |exe: &str, title: &str| Source::Window { exe: exe.into(), class: "C".into(), title: title.into() };
        let mut c = ScreenConfig { width: 0.7, source: window("Discord.exe", "#general"), ..Default::default() };
        c.remember_width();
        assert!(!c.show(Source::Monitor(0)));
        c.width = 2.0;
        assert!(c.show(window("discord.exe", "@Mika")) && c.width == 0.7);
        let store = |title| window("ApplicationFrameHost.exe", title);
        c.show(store("Photos"));
        c.remember_width();
        assert!(!c.show(store("Calculator")), "another app in the same program");
        for i in 0..100 {
            c.show(Source::Monitor(i));
            c.remember_width();
        }
        assert!(c.widths.len() == WIDTHS && c.show(Source::Monitor(99)) && !c.show(Source::Monitor(0)));
        c.widths = vec![("a".into(), 99.0), ("b".into(), f32::NAN)];
        assert_eq!(c.checked().widths, [("a".to_string(), MAX_WIDTH)]);
    }

    fn with_file(name: &str, test: impl Fn(&dyn Fn(&str) -> Config, &Path)) {
        let dir = std::env::temp_dir().join(format!("luma-ovr-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let load = |text: &str| {
            std::fs::write(&file, text).unwrap();
            Config::load(&file)
        };
        test(&load, &file);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Versions 0.6 to 0.18 had a zoom of the view, with settings of its own.
    #[test]
    fn settings_of_the_zoom_that_is_gone_do_no_harm() {
        with_file("old-zoom", |load, file| {
            let c = load(
                r#"{ "glide": 0.3, "widgets": {
                    "gesture": { "on": false, "bar_edge": "Left" },
                    "zoom": { "on": true, "hand": 1, "takes": [], "lower": true,
                        "look": { "place": "Hand", "zoom": 4.0, "size": 40.0, "frame": true, "left_hand": false, "steady": true } }
                } }"#,
            );
            assert_eq!(c.glide, 0.3);
            assert_eq!(c.widgets["gesture"]["bar_edge"], "Left");
            c.save(file).unwrap();
            assert_eq!(Config::load(file), c);
        });
    }

    #[test]
    fn survives_missing_damaged_and_partial_files() {
        with_file("damaged", |load, file| {
            assert_eq!(Config::load(file), Config::default());
            assert_eq!(load("{ not json"), Config::default());
            let c = load(r#"{"accent": "red", "screens": [{"width": 900.0, "locked": true}, 7], "layouts": [[], 3]}"#);
            assert_eq!(c.theme, Theme::default());
            assert_eq!(c.bars(), Bars::default());
            assert_eq!(c.screens.len(), 1);
            assert_eq!((c.screens[0].width, c.screens[0].locked), (MAX_WIDTH, true));
            assert_eq!(c.layouts, vec![Some(vec![]), None, None]);
            let mut c = Config::default();
            c.auto_recenter = true;
            c.pointer_smoothing = 0.35;
            c.luma_widths = vec![("app".into(), 0.7)];
            c.lumas = Lumas { show: crate::luma::Show::Full, side: Some(crate::luma::Side::Right), tug: 0.5, ..Lumas::default() };
            c.screens.push(ScreenConfig { luma: true, ..ScreenConfig::default() });
            c.screens[0].place = Some(Pose::IDENTITY);
            c.screens[0].home = Some(Pose::IDENTITY);
            c.screens[0].anchor = Anchor::Follow { device: "left".into(), offset: Pose::IDENTITY };
            c.screens[0].source = Source::Window { exe: "a.exe".into(), class: "b".into(), title: "c".into() };
            c.window_bars = false;
            c.bar_edge = Edge::Top;
            c.screens[0].bar_edge = Some(Edge::Left);
            c.layouts[1] = Some(c.screens.clone());
            c.save(file).unwrap();
            assert_eq!(Config::load(file), c);
        });
    }

    #[test]
    fn no_screens_at_all_is_a_choice_and_is_kept() {
        with_file("none", |load, _| assert!(load(r#"{"screens": []}"#).screens.is_empty()));
    }

    #[test]
    fn settings_from_the_one_screen_version_carry_over() {
        with_file("old", |load, _| {
            let c = load(
                r#"{"accent":[76,196,255],"monitor":1,"width":2.5,"curve":0.2,"grip_force":0.6,"locked":true,"visible":false,
                "place":{"pos":[0.3,-0.3,-0.9],"rot":[0.0,0.0,0.0,1.0]}}"#,
            );
            assert_eq!((c.theme.accent, c.theme.glass, c.grip_force), ([76, 196, 255], Default::default(), 0.6));
            let s = &c.screens[0];
            assert_eq!((s.source.clone(), s.width, s.curve, s.locked), (Source::Monitor(1), 2.5, 0.2, true));
            assert_eq!(s.place.unwrap().pos.z, -0.9);
        });
    }

    #[test]
    fn themes_are_kept_and_an_old_accent_becomes_ones_own() {
        with_file("theme", |load, file| {
            let c = load(r#"{"accent":[76,196,255]}"#);
            assert_eq!((c.theme.accent, c.own_theme), ([76, 196, 255], Some(c.theme)));
            assert_eq!(load(r#"{"accent":[255,106,69]}"#).own_theme, None);
            let mut c = Config { theme: crate::ui::READY[1].1, own_theme: Some(c.theme), ..Config::default() };
            c.save(file).unwrap();
            assert_eq!(Config::load(file), c);
            // One damaged part does not cost the rest.
            c = load(r#"{"theme":{"accent":[181,131,255],"glass":{"tint":7.0}}}"#);
            assert_eq!((c.theme.accent, c.theme.glass.tint, c.theme.glass.light), ([181, 131, 255], 1.0, 0.8));
        });
    }
}
