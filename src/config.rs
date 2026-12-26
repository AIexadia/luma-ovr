//! Settings, kept in one file next to the app.

use crate::space::Pose;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const MIN_WIDTH: f32 = 0.2;
pub const MAX_WIDTH: f32 = 6.0;
/// The most the screen can wrap around, as a share of a full circle.
pub const MAX_CURVE: f32 = 0.3;
pub const MIN_OPACITY: f32 = 0.1;
/// Widths the slider covers. Each bit of travel grows the screen by the same share.
const SLIDER_WIDTHS: (f32, f32) = (0.4, 4.0);

/// The settings that have a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Size,
    Curve,
    Opacity,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub accent: [u8; 3],
    pub monitor: usize,
    pub width: f32,
    pub curve: f32,
    pub opacity: f32,
    /// Most pictures a second. 0 means as many as the monitor makes.
    pub fps: u32,
    /// How hard to squeeze an Index controller to grab, 0 to 1.
    pub grip_force: f32,
    /// Seconds a carried screen trails behind the hand. 0 follows exactly.
    pub glide: f32,
    /// Open a picture frame when both hands make the framing gesture.
    pub photo_gesture: bool,
    /// Take pictures from the left eye instead of the right.
    pub photo_left_eye: bool,
    /// Where pictures go. Empty means "VR Overlay" in the Pictures folder.
    pub photo_folder: String,
    pub locked: bool,
    pub visible: bool,
    /// Where the screen was left, in room coordinates.
    pub place: Option<Pose>,
}

impl Default for Config {
    fn default() -> Self {
        Config { accent: [0xff, 0x6a, 0x45], monitor: 0, width: 1.6, curve: 0.11, opacity: 1.0, fps: 60, grip_force: 0.7, glide: 0.16, photo_gesture: true, photo_left_eye: false, photo_folder: String::new(), locked: false, visible: true, place: None }
    }
}

impl Config {
    /// Reads the file. A missing or damaged one gives the defaults, never an error.
    pub fn load(path: &Path) -> Config {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut c: Config = serde_json::from_str(&text).unwrap_or_default();
        c.width = if c.width.is_finite() { c.width.clamp(MIN_WIDTH, MAX_WIDTH) } else { 1.6 };
        let within = |v: f32, lo: f32, hi: f32, or: f32| if v.is_finite() { v.clamp(lo, hi) } else { or };
        c.curve = within(c.curve, 0.0, MAX_CURVE, 0.11);
        c.opacity = within(c.opacity, MIN_OPACITY, 1.0, 1.0);
        c.grip_force = within(c.grip_force, 0.05, 0.95, 0.7);
        c.glide = within(c.glide, 0.0, 1.0, 0.16);
        c.place = c.place.filter(|p| p.is_sane());
        c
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
        let mut c = Config::default();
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
    fn survives_missing_damaged_and_partial_files() {
        let dir = std::env::temp_dir().join(format!("vr-overlay-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(Config::load(&file), Config::default());
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Config::load(&file), Config::default());
        std::fs::write(&file, r#"{"width": 900.0, "locked": true}"#).unwrap();
        let c = Config::load(&file);
        assert_eq!((c.width, c.locked), (MAX_WIDTH, true));
        let c = Config { place: Some(Pose::IDENTITY), ..Config::default() };
        c.save(&file).unwrap();
        assert_eq!(Config::load(&file), c);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
