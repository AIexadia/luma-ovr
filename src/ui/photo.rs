//! The pieces of the picture frame held between the hands.
use super::draw::*;
use tiny_skia::Pixmap;

/// Side of the corner picture in pixels, and how far in the corner itself is.
pub const CORNER: u32 = 128;
pub const CORNER_INSET: f32 = 16.0;
pub const HINT: (u32, u32) = (720, 128);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    RaiseHands,
    PullTrigger,
    Saved,
    Failed,
}

/// The top left corner. The others are the same picture, turned.
pub fn corner(accent: [u8; 3]) -> Pixmap {
    let mut c = Canvas::new(CORNER, CORNER);
    let [r, g, b] = accent;
    // Over the edges of a 24 unit box, as icons are drawn.
    let path = "M3 20.5V8A5 5 0 0 1 8 3H20.5";
    let mid = CORNER as f32 / 2.0;
    c.line(path, (mid, mid), CORNER as f32, 4.4, [0, 0, 0, 40]);
    c.line(path, (mid, mid), CORNER as f32, 3.0, [0, 0, 0, 90]);
    c.line(path, (mid, mid), CORNER as f32, 2.0, [r, g, b, 255]);
    c.finish()
}

/// A thin side, 16 times as long as it is tall like the pointer's beam.
pub fn side() -> Pixmap {
    let mut c = Canvas::new(256, 16);
    c.flat(Rect::new(0.0, 0.0, 256.0, 16.0), 0.0, [0, 0, 0, 70]);
    c.flat(Rect::new(0.0, 5.0, 256.0, 6.0), 0.0, [255, 255, 255, 190]);
    c.finish()
}

pub fn hint(h: Hint, accent: [u8; 3]) -> Pixmap {
    let (path, text) = match h {
        Hint::RaiseHands => (icon::CAMERA, "Hold up both hands"),
        Hint::PullTrigger => (icon::CAMERA, "Pull a trigger to take it"),
        Hint::Saved => (icon::CHECK, "Saved to your pictures"),
        Hint::Failed => (icon::CLOSE, "That picture didn't work"),
    };
    let face = Face::Body(600.0);
    let wide = Canvas::text_width(face, 36.0, text) + 150.0;
    let mut c = Canvas::new(HINT.0, HINT.1);
    let r = Rect::new((HINT.0 as f32 - wide) / 2.0, 18.0, wide, 88.0);
    c.shadow(r, 44.0, 22.0, 6.0, 110);
    c.glass(r, 44.0);
    let [cr, cg, cb] = accent;
    c.icon(path, (r.x + 52.0, 62.0), 44.0, [cr, cg, cb, 255]);
    c.text(face, 36.0, (r.x + 92.0, 62.0), INK, text);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_fit_their_picture() {
        for h in [Hint::RaiseHands, Hint::PullTrigger, Hint::Saved, Hint::Failed] {
            let p = hint(h, [255, 106, 69]);
            for y in 0..HINT.1 {
                assert_eq!(p.pixel(0, y).unwrap().alpha(), 0, "{h:?}");
            }
        }
    }
}
