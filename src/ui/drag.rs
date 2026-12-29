//! What is seen while something is carried from one screen to another.

use super::draw::*;
use super::Theme;
use tiny_skia::Pixmap;

const SIZE: (u32, u32) = (720, 200);
/// The label's height over its width.
pub const ASPECT: f32 = SIZE.1 as f32 / SIZE.0 as f32;

/// The frame's picture is this much wider than the screen, for its shine.
pub const GROWN: f32 = 1.06;
/// Pixels along the longest side of the screen in the frame.
const LONGEST: f32 = 1000.0;

const WARN: [u8; 3] = [0xff, 0xb4, 0x54];

/// What will happen to it.
#[derive(Clone, Debug, PartialEq)]
pub enum Label {
    Onto(String),
    Nowhere,
    Refused,
    Blocked(String),
}

impl Label {
    fn words(&self) -> (&str, &str) {
        match self {
            Label::Onto(name) => ("Let go to drop in", name),
            Label::Nowhere => ("Not over a screen", "Let go to put it back"),
            Label::Refused => ("Runs as administrator", "Windows blocks drops here"),
            Label::Blocked(name) => ("Can't be reached now", name),
        }
    }
}

/// The label beside the pointer, with a cutout of what was taken.
pub fn carried(label: &Label, cutout: Option<&Pixmap>, theme: &Theme) -> Pixmap {
    let (small, large) = label.words();
    let warns = matches!(label, Label::Refused | Label::Blocked(_));
    let (thin, thick) = (Face::Body(500.0), Face::Body(650.0));
    let picture = Rect::new(0.0, 0.0, 168.0, 112.0);
    let room = SIZE.0 as f32 - 52.0 - picture.w - 72.0;
    let large = Canvas::fit(thick, 38.0, room, large);
    let words = Canvas::text_width(thin, 28.0, small).max(Canvas::text_width(thick, 38.0, &large));
    let wide = 20.0 + picture.w + 26.0 + words + 40.0;
    let mut c = Canvas::new(SIZE.0, SIZE.1, theme);
    let r = Rect::new((SIZE.0 as f32 - wide) / 2.0, 16.0, wide, 152.0);
    c.shadow(r, 36.0, 26.0, 8.0, 120);
    c.glass(r, 36.0);
    let picture = picture.shift(r.x + 20.0, r.y + 20.0);
    match cutout {
        Some(p) => c.photo(picture, 20.0, p),
        None => {
            c.well(picture, 20.0);
            c.icon(icon::WINDOW, picture.center(), 56.0, INK);
        }
    }
    let x = picture.x + picture.w + 26.0;
    c.text(thin, 28.0, (x, r.y + 50.0), if warns { with(WARN, 255) } else { SOFT }, small);
    c.text(thick, 38.0, (x, r.y + 98.0), INK, &large);
    c.finish()
}

/// A shining frame for a screen of this height over width.
pub fn frame(aspect: f32, ready: bool, theme: &Theme) -> Pixmap {
    let k = LONGEST / aspect.max(1.0);
    let (w, h) = (k, (k * aspect).max(16.0));
    // As much on every side as the width grows by.
    let margin = w * (GROWN - 1.0) / 2.0;
    let mut c = Canvas::new((w + 2.0 * margin).round() as u32, (h + 2.0 * margin).round() as u32, theme);
    let color = if ready { theme.accent } else { WARN };
    c.halo(Rect::new(margin, margin, w, h), w.min(h) * 0.022, margin, color);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fit_and_frames_leave_the_screen_clear() {
        let theme = Theme::default();
        let long = "A window with a title that goes on and on and on".to_string();
        for l in [Label::Onto(long.clone()), Label::Nowhere, Label::Refused, Label::Blocked(long)] {
            let p = carried(&l, None, &theme);
            for y in 0..SIZE.1 {
                assert_eq!(p.pixel(0, y).unwrap().alpha() + p.pixel(SIZE.0 - 1, y).unwrap().alpha(), 0, "{l:?}");
            }
        }
        for aspect in [0.3, 0.5625, 2.5] {
            let p = frame(aspect, true, &theme);
            let (w, h) = (p.width(), p.height());
            assert_eq!(p.pixel(w / 2, h / 2).unwrap().alpha(), 0);
            assert!(p.pixel(w / 2, 0).unwrap().alpha() < 8, "the shine is cut off");
            let lit = (0..h / 2).map(|y| p.pixel(w / 2, y).unwrap().alpha()).max();
            assert_eq!(lit, Some(255));
        }
    }
}
