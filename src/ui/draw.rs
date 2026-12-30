use super::theme::{contrast, Glass, Palette, Rgb, Theme};
use ab_glyph::{Font, FontRef, FontVec, PxScale, ScaleFont, VariableFont};
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Rect {
        Rect::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    pub fn shift(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

pub type Rgba = [u8; 4];

pub fn with([r, g, b]: Rgb, alpha: u8) -> Rgba {
    [r, g, b, alpha]
}

pub const INK: Rgba = [0xf3, 0xf3, 0xf1, 255];
pub const SOFT: Rgba = [0xcf, 0xd1, 0xd4, 255];

#[derive(Clone, Copy)]
pub enum Face {
    Body(f32),
    Title(f32),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Idle,
    Hover,
    Down,
    /// Switched on: filled with the accent.
    On([u8; 3]),
}

pub mod icon {
    pub const MIC: &str = "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3M6 11a6 6 0 0 0 12 0M12 17v4";
    pub const MIC_LOUD: &str = "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3M6 11a6 6 0 0 0 12 0M12 17v4M2.5 7v6M21.5 7v6";
    pub const MINUS: &str = "M5 12h14";
    pub const PLUS: &str = "M12 5v14M5 12h14";
    pub const SLIDERS: &str = "M4 8h9M19 8h1M4 16h1M11 16h9M16 5.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5M8 13.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5";
    pub const MONITOR: &str = "M3 4h18v12H3zM8 20h8M12 16v4";
    pub const WINDOW: &str = "M3 5h18v14H3zM3 9h18M6 7h.01";
    pub const KEYBOARD: &str = "M2 6h20v12H2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10";
    pub const SAVE: &str = "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6";
    pub const NEXT: &str = "M9 5l7 7l-7 7";
    pub const CLOSE: &str = "M6 6l12 12M18 6L6 18";
    pub const LOCK: &str = "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3";
    pub const UNLOCK: &str = "M6 11h12v9H6zM8.5 11V7a3.5 3.5 0 0 1 6.8-1.2";
    pub const HIDE: &str = "M2 12s4-6.5 10-6.5S22 12 22 12s-4 6.5-10 6.5S2 12 2 12zM12 9.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 0 0 0-5M4 20L20 4";
    pub const SHOW: &str = "M2 12s4-6.5 10-6.5S22 12 22 12s-4 6.5-10 6.5S2 12 2 12zM12 9.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 0 0 0-5";
    pub const HERE: &str = "M3 5h18v11H3zM12 23v-5M9 20.5l3-3l3 3";
    pub const CAMERA: &str = "M3 8h4l2-3h6l2 3h4v11H3zM12 10a3.5 3.5 0 1 0 0 7a3.5 3.5 0 1 0 0-7";
    pub const TAP: &str = "M12 11.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5M7.5 18.5a6.4 6.4 0 1 1 9 0M4.6 21.4a10.5 10.5 0 1 1 14.8 0";
    pub const UPDATE: &str = "M12 4v11M7.5 10.5l4.5 4.5l4.5-4.5M5 20h14";
    pub const STAR: &str = "M12 2.8l2.8 5.9l6.4 .8l-4.7 4.4l1.2 6.4L12 17.2l-5.7 3.1l1.2-6.4L2.8 9.5l6.4-.8z";
    pub const PREVIOUS: &str = "M15 5l-7 7l7 7";
    pub const CHECK: &str = "M5 13l4.5 4.5L19 7";
    pub const QUIT: &str = "M12 3v8M7 6a8 8 0 1 0 10 0";
}

pub struct Canvas {
    map: Pixmap,
    pub look: Palette,
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn round_rect(r: Rect, radius: f32) -> Option<Path> {
    let q = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let k = q * 0.4477; // distance of the curve handles from the corner
    let (l, t, rt, b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let mut p = PathBuilder::new();
    p.move_to(l + q, t);
    p.line_to(rt - q, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + q);
    p.line_to(rt, b - q);
    p.cubic_to(rt, b - k, rt - k, b, rt - q, b);
    p.line_to(l + q, b);
    p.cubic_to(l + k, b, l, b - k, l, b - q);
    p.line_to(l, t + q);
    p.cubic_to(l, t + k, l + k, t, l + q, t);
    p.close();
    p.finish()
}

/// How far outside a rounded corner a point is; negative inside. `dx` and `dy`
/// are measured from the corner's centre, outwards.
fn edge_distance(dx: f32, dy: f32, radius: f32) -> f32 {
    let (ox, oy) = (dx.max(0.0), dy.max(0.0));
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - radius
}

/// The color a part of the way (0 to 1) along the stops.
fn blend(stops: &[(f32, Rgba)], t: f32) -> [f32; 4] {
    let after = stops.iter().position(|s| s.0 > t).unwrap_or(stops.len());
    let (Some(a), b) = (stops.get(after.saturating_sub(1)), stops.get(after)) else { return [0.0; 4] };
    let b = b.unwrap_or(a);
    let k = if b.0 > a.0 { ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
    [0, 1, 2, 3].map(|i| a.1[i] as f32 + (b.1[i] as f32 - a.1[i] as f32) * k)
}

fn vertical(r: Rect, stops: &[(f32, Rgba)]) -> Shader<'static> {
    let stops = stops.iter().map(|&(p, c)| GradientStop::new(p, color(c))).collect();
    LinearGradient::new(
        Point::from_xy(r.x, r.y),
        Point::from_xy(r.x, r.y + r.h),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(Color::BLACK))
}

fn paint(shader: Shader<'static>) -> Paint<'static> {
    Paint { shader, anti_alias: true, ..Paint::default() }
}

fn font(face: Face) -> FontRef<'static> {
    static BODY: OnceLock<FontRef<'static>> = OnceLock::new();
    static TITLE: OnceLock<FontRef<'static>> = OnceLock::new();
    let (cell, bytes, weight): (_, &'static [u8], f32) = match face {
        Face::Body(w) => (&BODY, include_bytes!("../../assets/fonts/Figtree.ttf"), w),
        Face::Title(w) => (&TITLE, include_bytes!("../../assets/fonts/Sora.ttf"), w),
    };
    let mut f = cell.get_or_init(|| FontRef::try_from_slice(bytes).expect("bundled font")).clone();
    f.set_variation(b"wght", weight);
    f
}

impl Canvas {
    pub fn new(w: u32, h: u32, theme: &Theme) -> Canvas {
        Canvas::over(Pixmap::new(w, h).expect("panel sizes are fixed and non-zero"), theme)
    }

    /// Goes on drawing over a finished picture. Keep a copy of the parts that
    /// rarely change and start from that: drawing keys and shadows is slow.
    pub fn over(map: Pixmap, theme: &Theme) -> Canvas {
        Canvas { map, look: Palette::of(theme) }
    }

    /// Copies an area back from an earlier picture of the same size.
    pub fn restore(&mut self, r: Rect, from: &Pixmap) {
        assert_eq!((self.map.width(), self.map.height()), (from.width(), from.height()));
        let (w, h) = (from.width() as usize, from.height() as usize);
        let (x0, x1) = ((r.x.max(0.0) as usize).min(w), ((r.x + r.w).ceil().max(0.0) as usize).min(w));
        let (y0, y1) = ((r.y.max(0.0) as usize).min(h), ((r.y + r.h).ceil().max(0.0) as usize).min(h));
        for y in y0..y1 {
            let row = (y * w + x0) * 4..(y * w + x1.max(x0)) * 4;
            self.map.data_mut()[row.clone()].copy_from_slice(&from.data()[row]);
        }
    }

    /// A copy of an area, to put back with `stamp`. It must lie on the canvas.
    pub fn lift(&self, r: Rect) -> Pixmap {
        let mut out = Pixmap::new(r.w.ceil() as u32, r.h.ceil() as u32).expect("the area is not empty");
        let (from, to) = (self.map.width() as usize * 4, out.width() as usize * 4);
        let start = r.y as usize * from + r.x as usize * 4;
        for (y, row) in out.data_mut().chunks_exact_mut(to).enumerate() {
            row.copy_from_slice(&self.map.data()[start + y * from..][..to]);
        }
        out
    }

    /// Replaces an area with one from `lift`.
    pub fn stamp(&mut self, r: Rect, tile: &Pixmap) {
        let (to, from) = (self.map.width() as usize * 4, tile.width() as usize * 4);
        let start = r.y as usize * to + r.x as usize * 4;
        for (y, row) in tile.data().chunks_exact(from).enumerate() {
            self.map.data_mut()[start + y * to..][..from].copy_from_slice(row);
        }
    }

    pub fn finish(self) -> Pixmap {
        self.map
    }

    /// Colors a rounded rectangle, one row at a time. `ink` runs from top to
    /// bottom and `cover` says how much of it a pixel gets, from its distance to
    /// the edge (negative inside). It must not change further in than `inside`,
    /// and nothing is drawn further out than `outside`. Everything made of glass
    /// and keys goes through here, so it is much of what a panel costs.
    fn rounded(&mut self, r: Rect, radius: f32, (inside, outside): (f32, f32), ink: &[(f32, Rgba)], cover: impl Fn(f32) -> f32) {
        let (cx, cy) = r.center();
        let q = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
        let (bx, by) = (r.w / 2.0 - q, r.h / 2.0 - q);
        let w = self.map.width() as usize;
        let span = |from: f32, to: f32, most: u32| {
            let at = |v: f32| v.clamp(0.0, most as f32) as usize;
            at(from.floor())..at(to.ceil())
        };
        for y in span(r.y - outside, r.y + r.h + outside, self.map.height()) {
            let c = blend(ink, (y as f32 + 0.5 - r.y) / r.h);
            let dy = (y as f32 + 0.5 - cy).abs() - by;
            // How far a corner's arc of some radius reaches sideways in this row.
            let arc = |radius: f32| (radius * radius - dy.max(0.0).powi(2)).max(0.0).sqrt();
            let half = bx + arc(q + outside);
            let across = span(cx - half, cx + half, self.map.width());
            // From here to the middle the distance matters no more, or only
            // the distance to the top and bottom does.
            let half = if q >= inside && dy < q - inside { bx + arc(q - inside) } else { bx - (inside - q).max(0.0) } - 1.0;
            let middle = if half > 0.0 { span(cx - half, cx + half, self.map.width()) } else { across.end..across.end };
            let row = &mut self.map.data_mut()[y * w * 4..][..w * 4];
            let mut put = |xs: std::ops::Range<usize>, d: f32| {
                // Fits 16 bits, which lets the processor do many at once.
                let a = (cover(d) * c[3] * (256.0 / 255.0)).round() as u16;
                if a == 0 {
                    return;
                }
                let add = [c[0], c[1], c[2], 255.0].map(|c| c.round() as u16 * a + 128);
                for p in row[xs.start * 4..xs.end * 4].chunks_exact_mut(4) {
                    for (d, add) in p.iter_mut().zip(add) {
                        *d = ((*d as u16 * (256 - a) + add) >> 8) as u8;
                    }
                }
            };
            for x in (across.start..middle.start).chain(middle.end..across.end) {
                put(x..x + 1, edge_distance((x as f32 + 0.5 - cx).abs() - bx, dy, q));
            }
            put(middle.clone(), dy - q);
        }
    }

    fn fill(&mut self, r: Rect, radius: f32, ink: &[(f32, Rgba)]) {
        self.rounded(r, radius, (1.0, 1.0), ink, |d| (0.5 - d).clamp(0.0, 1.0));
    }

    /// A line just inside the edge.
    fn edge(&mut self, r: Rect, radius: f32, width: f32, ink: &[(f32, Rgba)]) {
        self.rounded(r, radius, (width + 1.0, 1.0), ink, |d| (0.5 - d).clamp(0.0, 1.0) - (0.5 - d - width).clamp(0.0, 1.0));
    }

    /// A bright line around a rectangle that shines outwards and a little in.
    pub fn halo(&mut self, r: Rect, radius: f32, shine: f32, c: Rgb) {
        const LINE: f32 = 5.0;
        self.rounded(r, radius, (LINE + shine, shine), &[(0.0, with(c, 255))], |d| {
            let off = if d > 0.0 { d } else { (-d - LINE).max(0.0) };
            let glow = (1.0 - off / shine).clamp(0.0, 1.0).powi(3) * if d > 0.0 { 0.55 } else { 0.35 };
            let line = (0.5 - d).clamp(0.0, 1.0) - (0.5 - d - LINE).clamp(0.0, 1.0);
            line + glow * (1.0 - line)
        });
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        self.fill(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, &[(0.0, c)]);
    }

    /// A panel's empty plates of glass, each a rectangle, its corner radius and
    /// whether it casts a shadow. Kept after the first time: large plates are
    /// slow to draw, and panels redraw whenever a pointer moves between buttons.
    pub fn plates(w: u32, h: u32, theme: &Theme, plates: &[(Rect, f32, bool)]) -> Canvas {
        Canvas::over(Pixmap::clone(&Canvas::kept_plates(w, h, theme, plates)), theme)
    }

    /// The same, to `restore` from.
    pub fn kept_plates(w: u32, h: u32, theme: &Theme, plates: &[(Rect, f32, bool)]) -> Arc<Pixmap> {
        type Kept = (Vec<(Rect, f32, bool)>, Glass, Arc<Pixmap>);
        static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let known = kept.iter().position(|(p, _, m)| p == plates && (m.width(), m.height()) == (w, h));
        if let Some((_, glass, map)) = known.map(|i| &kept[i]) {
            if *glass == theme.glass {
                return map.clone();
            }
        }
        let mut c = Canvas::new(w, h, theme);
        for &(r, radius, shadow) in plates {
            if shadow {
                c.shadow(r, radius, 26.0, 6.0, 120);
            }
            c.glass(r, radius);
        }
        // One for each kind of panel is plenty. Those of an old theme go first.
        if let Some(i) = known.or((kept.len() == 10).then_some(0)) {
            kept.remove(i);
        }
        let map = Arc::new(c.finish());
        kept.push((plates.to_vec(), theme.glass, map.clone()));
        map
    }

    /// A blurred shadow. It is what many stacked outlines, each a little
    /// smaller, add up to, worked out from the distance to the edge.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, drop: f32, alpha: u8) {
        const STEPS: usize = 14;
        /// Entries in the table for each pixel of distance.
        const FINE: f32 = 8.0;
        let a = (alpha as f32 / STEPS as f32 * 1.4).round().max(1.0) / 255.0;
        let reach = blur / 2.0 + 1.0;
        let cover = |d: f32| {
            1.0 - (0..STEPS).fold(1.0, |through, i| {
                let grow = blur * (1.0 - 2.0 * i as f32 / STEPS as f32) / 2.0;
                through * (1.0 - a * (0.5 - (d - grow)).clamp(0.0, 1.0))
            })
        };
        let table: Vec<f32> = (0..=(2.0 * reach * FINE) as usize).map(|i| cover(i as f32 / FINE - reach)).collect();
        self.rounded(r.shift(0.0, drop), radius, (reach, reach), &[(0.0, [0, 0, 0, 255])], |d| {
            table[(((d + reach) * FINE).round().max(0.0) as usize).min(table.len() - 1)]
        });
    }

    pub fn glass(&mut self, r: Rect, radius: f32) {
        let [a, b, c] = self.look.glass;
        self.fill(r, radius, &[(0.0, with(a, 0xf5)), (0.45, with(b, 0xf7)), (1.0, with(c, 0xfa))]);
        self.edge(r, radius, 1.5, &[(0.0, [255, 255, 255, 110]), (0.35, [255, 255, 255, 34]), (1.0, [255, 255, 255, 22])]);
    }

    pub fn well(&mut self, r: Rect, radius: f32) {
        let [a, b, c] = self.look.well;
        self.fill(r, radius, &[(0.0, with(a, 255)), (0.25, with(b, 255)), (1.0, with(c, 255))]);
        self.edge(r, radius, 1.5, &[(0.0, [0, 0, 0, 0]), (0.7, [255, 255, 255, 8]), (1.0, [255, 255, 255, 44])]);
    }

    /// A raised key. Returns where its face ended up, for the label.
    pub fn key(&mut self, r: Rect, radius: f32, key: Key) -> Rect {
        self.key_shadow(r, radius);
        self.key_face(r, radius, self.look.key(key), key == Key::Down)
    }

    pub fn key_shadow(&mut self, r: Rect, radius: f32) {
        self.shadow(r, radius, 14.0, 6.0, 90);
    }

    /// The key itself, from top to bottom color. Its edge reaches 4 pixels
    /// below `r`; the shadow is separate so that it can be drawn just once.
    pub fn key_face(&mut self, r: Rect, radius: f32, (top, bottom): (Rgba, Rgba), down: bool) -> Rect {
        let face = if down { r.shift(0.0, 3.0) } else { r };
        self.fill(r.shift(0.0, 4.0), radius, &[(0.0, with(self.look.under, 255))]);
        self.fill(face, radius, &[(0.0, top), (1.0, bottom)]);
        self.edge(face, radius, 1.5, &[(0.0, [255, 255, 255, 96]), (0.4, [255, 255, 255, 14]), (1.0, [255, 255, 255, 6])]);
        face
    }

    pub fn pill(&mut self, r: Rect, accent: [u8; 3]) {
        let [cr, cg, cb] = accent;
        let round = r.h.min(r.w) / 2.0;
        self.fill(r, round, &[(0.0, [cr, cg, cb, 255])]);
        self.edge(r, round, 1.5, &[(0.0, [255, 255, 255, 130]), (0.6, [255, 255, 255, 0]), (1.0, [255, 255, 255, 0])]);
    }

    /// The shiny white knob of sliders and switches.
    pub fn knob(&mut self, x: f32, y: f32, r: f32) {
        self.shadow(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, 12.0, 5.0, 130);
        let box_ = Rect::new(x - r, y - r, 2.0 * r, 2.0 * r);
        self.fill(box_, r, &[(0.0, [255, 255, 255, 255]), (1.0, [0xd2, 0xd4, 0xd9, 255])]);
    }

    /// An on/off switch, 104 by 60.
    pub fn switch(&mut self, x: f32, y: f32, on: bool, accent: [u8; 3]) {
        let s = Rect::new(x, y, 104.0, 60.0);
        if on {
            self.pill(s, accent);
        } else {
            self.well(s, 30.0);
        }
        self.knob(if on { x + 74.0 } else { x + 30.0 }, y + 30.0, 23.0);
    }

    /// A square picture with round corners, scaled to `r`. Solid RGBA.
    pub fn cover(&mut self, r: Rect, radius: f32, side: u32, px: &[u8]) {
        let Some(size) = IntSize::from_wh(side, side) else { return };
        let Some(map) = Pixmap::from_vec(px.to_vec(), size) else { return };
        self.photo(r, radius, &map);
    }

    /// A picture that fills a rounded rectangle.
    pub fn photo(&mut self, r: Rect, radius: f32, map: &Pixmap) {
        let Some(path) = round_rect(r, radius) else { return };
        let fit = Transform::from_translate(r.x, r.y).pre_scale(r.w / map.width() as f32, r.h / map.height() as f32);
        let shader = Pattern::new(map.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, 1.0, fit);
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        self.map.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        self.edge(r, radius, 1.5, &[(0.0, [255, 255, 255, 90]), (1.0, [255, 255, 255, 30])]);
    }

    /// A picture as it is, scaled to a rectangle.
    pub fn photo_plain(&mut self, r: Rect, map: &Pixmap) {
        let fit = Transform::from_translate(r.x, r.y).pre_scale(r.w / map.width() as f32, r.h / map.height() as f32);
        let how = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.map.draw_pixmap(0, 0, map.as_ref(), &how, fit, None);
    }

    pub fn path(&mut self, path: &Path, paint: &Paint) {
        self.map.fill_path(path, paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn outline(&mut self, path: &Path, width: f32, c: Rgba) {
        let stroke = Stroke { width, line_join: LineJoin::Round, ..Stroke::default() };
        self.map.stroke_path(path, &paint(Shader::SolidColor(color(c))), &stroke, Transform::identity(), None);
    }

    /// A part (0 to 1) of a circle's line, from its top clockwise.
    pub fn arc(&mut self, (x, y): (f32, f32), radius: f32, width: f32, part: f32, c: Rgba) {
        let steps = (part * 60.0).ceil().max(1.0) as i32;
        let mut p = PathBuilder::new();
        for i in 0..=steps {
            let turn = part * i as f32 / steps as f32 * std::f32::consts::TAU;
            let at = (x + radius * turn.sin(), y - radius * turn.cos());
            if i == 0 { p.move_to(at.0, at.1) } else { p.line_to(at.0, at.1) }
        }
        if let Some(p) = p.finish() {
            let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.map.stroke_path(&p, &paint(Shader::SolidColor(color(c))), &stroke, Transform::identity(), None);
        }
    }

    /// A rounded bar whose color runs from left to right.
    pub fn track(&mut self, r: Rect, stops: impl Iterator<Item = (f32, Rgb)>) {
        let stops = stops.map(|(p, c)| GradientStop::new(p, color(with(c, 255)))).collect();
        let ends = (Point::from_xy(r.x, r.y), Point::from_xy(r.x + r.w, r.y));
        let shader = LinearGradient::new(ends.0, ends.1, stops, SpreadMode::Pad, Transform::identity());
        if let (Some(p), Some(shader)) = (round_rect(r, r.h / 2.0), shader) {
            self.map.fill_path(&p, &paint(shader), FillRule::Winding, Transform::identity(), None);
        }
        self.edge(r, r.h / 2.0, 1.5, &[(0.0, [255, 255, 255, 90]), (1.0, [255, 255, 255, 40])]);
    }

    pub fn flat(&mut self, r: Rect, radius: f32, c: Rgba) {
        self.fill(r, radius, &[(0.0, c)]);
    }

    /// A screen seen from the front, bent by `curve` (0 to 1).
    pub fn bent_screen(&mut self, r: Rect, curve: f32, fill: Rgba) {
        let (l, t, rt, b, cx) = (r.x, r.y, r.x + r.w, r.y + r.h, r.x + r.w / 2.0);
        let (out, inn) = (r.h * 0.10 * curve, r.h * 0.62 * curve);
        let mut p = PathBuilder::new();
        p.move_to(l, t - out);
        p.quad_to(cx, t + inn, rt, t - out);
        p.line_to(rt, b + out);
        p.quad_to(cx, b - inn, l, b + out);
        p.close();
        let Some(p) = p.finish() else { return };
        self.map.fill_path(&p, &paint(Shader::SolidColor(color(fill))), FillRule::Winding, Transform::identity(), None);
        let stroke = Stroke { width: 4.0, line_join: LineJoin::Round, ..Stroke::default() };
        self.map.stroke_path(&p, &paint(Shader::SolidColor(color(INK))), &stroke, Transform::identity(), None);
    }

    /// A line through the points with a glow below it, down to `floor`.
    pub fn graph(&mut self, points: &[(f32, f32)], floor: f32, width: f32, accent: [u8; 3]) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
        let [r, g, b] = accent;
        let trail = |p: &mut PathBuilder| points.iter().for_each(|&(x, y)| p.line_to(x, y));
        let mut under = PathBuilder::new();
        under.move_to(first.0, floor);
        trail(&mut under);
        under.line_to(last.0, floor);
        under.close();
        if let Some(p) = under.finish() {
            let top = points.iter().map(|p| p.1).fold(floor, f32::min);
            let glow = vertical(Rect::new(0.0, top, 1.0, (floor - top).max(1.0)), &[(0.0, [r, g, b, 110]), (1.0, [r, g, b, 0])]);
            self.map.fill_path(&p, &paint(glow), FillRule::Winding, Transform::identity(), None);
        }
        let mut line = PathBuilder::new();
        line.move_to(first.0, first.1);
        trail(&mut line);
        if let Some(p) = line.finish() {
            let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.map.stroke_path(&p, &paint(Shader::SolidColor(color([r, g, b, 255]))), &stroke, Transform::identity(), None);
        }
    }

    /// Draws a 24 by 24 line icon centred on a point.
    pub fn icon(&mut self, path: &str, at: (f32, f32), size: f32, c: Rgba) {
        self.line(path, at, size, 1.9, c);
    }

    /// An icon with lines of another weight, in its own 24 by 24 units.
    pub fn line(&mut self, path: &str, (cx, cy): (f32, f32), size: f32, width: f32, c: Rgba) {
        let Ok(bez) = kurbo::BezPath::from_svg(path) else {
            debug_assert!(false, "bad icon {path}");
            return;
        };
        let mut p = PathBuilder::new();
        for el in bez.elements() {
            use kurbo::PathEl::*;
            match *el {
                MoveTo(a) => p.move_to(a.x as f32, a.y as f32),
                LineTo(a) => p.line_to(a.x as f32, a.y as f32),
                QuadTo(a, b) => p.quad_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32),
                CurveTo(a, b, d) => p.cubic_to(a.x as f32, a.y as f32, b.x as f32, b.y as f32, d.x as f32, d.y as f32),
                ClosePath => p.close(),
            }
        }
        let Some(p) = p.finish() else { return };
        let s = size / 24.0;
        let at = Transform::from_translate(cx - size / 2.0, cy - size / 2.0).pre_scale(s, s);
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        self.map.stroke_path(&p, &paint(Shader::SolidColor(color(c))), &stroke, at, None);
    }

    pub fn text_width(face: Face, size: f32, text: &str) -> f32 {
        layout(&font(face), size, text).1
    }

    /// Draws one line, vertically centred on `cy`. Returns its right edge.
    pub fn text(&mut self, face: Face, size: f32, (x, cy): (f32, f32), c: Rgba, text: &str) -> f32 {
        let f = font(face);
        let (glyphs, width) = layout(&f, size, text);
        let cap = f.as_scaled(PxScale::from(size)).ascent() * 0.72;
        let base = cy + cap / 2.0;
        let (w, h) = (self.map.width() as i32, self.map.height() as i32);
        for (other, id, gx) in glyphs {
            let g = id.with_scale_and_position(size, ab_glyph::point(x + gx, base));
            let outline = match other {
                Some(o) => o.outline_glyph(g),
                None => f.outline_glyph(g),
            };
            let Some(o) = outline else { continue };
            let b = o.px_bounds();
            let px = self.map.pixels_mut();
            o.draw(|dx, dy, cover| {
                let (ix, iy) = (b.min.x as i32 + dx as i32, b.min.y as i32 + dy as i32);
                if ix < 0 || iy < 0 || ix >= w || iy >= h {
                    return;
                }
                let d = &mut px[(iy * w + ix) as usize];
                let a = cover.min(1.0) * c[3] as f32 / 255.0;
                let mix = |s: f32, d: u8| (s * a + d as f32 * (1.0 - a)).round() as u8;
                let alpha = mix(255.0, d.alpha());
                let ch = |s: u8, d: u8| mix(s as f32, d).min(alpha);
                *d = PremultipliedColorU8::from_rgba(ch(c[0], d.red()), ch(c[1], d.green()), ch(c[2], d.blue()), alpha)
                    .expect("channels are clamped to alpha");
            });
        }
        x + width
    }

    /// `text`, or as much of it as fits in `width` with an ellipsis.
    pub fn fit(face: Face, size: f32, width: f32, text: &str) -> String {
        let line = text.split(['\r', '\n']).find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        let (glyphs, full) = layout(&font(face), size, line);
        if full <= width {
            return line.to_string();
        }
        let room = width - Self::text_width(face, size, "\u{2026}");
        let keep = glyphs.iter().filter(|(_, _, x)| *x <= room).count().saturating_sub(1);
        line.chars().take(keep).collect::<String>().trim_end().to_string() + "\u{2026}"
    }

    pub fn text_centered(&mut self, face: Face, size: f32, (cx, cy): (f32, f32), c: Rgba, text: &str) {
        let w = Self::text_width(face, size, text);
        self.text(face, size, (cx - w / 2.0, cy), c, text);
    }
}

/// Windows' own fonts, for letters the bundled ones lack: other alphabets in
/// window titles and messages. Loaded the first time such a letter turns up.
fn fallbacks() -> &'static [FontVec] {
    static FONTS: OnceLock<Vec<FontVec>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
        ["segoeui.ttf", "seguisym.ttf", "seguiemj.ttf", "YuGothM.ttc", "msyh.ttc", "malgun.ttf", "LeelawUI.ttf"]
            .iter()
            .filter_map(|f| FontVec::try_from_vec_and_index(std::fs::read(format!("{dir}{f}")).ok()?, 0).ok())
            .collect()
    })
}

/// A letter to draw: which font (None is the asked-for face), glyph, x.
type Placed = (Option<&'static FontVec>, ab_glyph::GlyphId, f32);

fn layout(f: &FontRef<'_>, size: f32, text: &str) -> (Vec<Placed>, f32) {
    let s = f.as_scaled(PxScale::from(size));
    let (mut x, mut prev, mut out) = (0.0, None, Vec::new());
    for ch in text.chars() {
        // Joiners and emoji style marks have no picture of their own.
        if ch.is_control() || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') {
            continue;
        }
        let id = f.glyph_id(ch);
        if id.0 == 0 {
            if let Some(other) = fallbacks().iter().find(|o| o.glyph_id(ch).0 != 0) {
                let id = other.glyph_id(ch);
                out.push((Some(other), id, x));
                x += other.as_scaled(PxScale::from(size)).h_advance(id);
                prev = None;
                continue;
            }
        }
        if let Some(p) = prev {
            x += s.kern(p, id);
        }
        out.push((None, id, x));
        x += s.h_advance(id);
        prev = Some(id);
    }
    (out, x)
}

/// Dark text on bright accents, light on dark ones.
pub fn ink_on(accent: Rgb) -> Rgba {
    const DARK: Rgb = [0x1a, 0x12, 0x0e];
    let light = [INK[0], INK[1], INK[2]];
    if contrast(DARK, accent) >= contrast(light, accent) { with(DARK, 255) } else { INK }
}

pub fn key_state(touch: super::Touch, action: super::Action, on: Option<[u8; 3]>) -> Key {
    if touch.presses(action) {
        Key::Down
    } else if let Some(accent) = on {
        Key::On(accent)
    } else if touch.hovers(action) {
        Key::Hover
    } else {
        Key::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_to_fit_and_short_text_is_not() {
        let face = Face::Body(500.0);
        assert_eq!(Canvas::fit(face, 30.0, 500.0, "  short\nsecond line"), "short");
        let cut = Canvas::fit(face, 30.0, 200.0, "a rather long window title that goes on");
        assert!(cut.ends_with('\u{2026}') && Canvas::text_width(face, 30.0, &cut) <= 200.0, "{cut}");
        assert_eq!(Canvas::fit(face, 30.0, 200.0, ""), "");
    }

    #[test]
    fn restore_puts_back_only_the_area() {
        let blank = Canvas::new(20, 20, &Theme::default()).finish();
        let mut c = Canvas::new(20, 20, &Theme::default());
        c.flat(Rect::new(0.0, 0.0, 20.0, 20.0), 0.0, INK);
        c.restore(Rect::new(5.0, 5.0, 100.0, 5.0), &blank);
        let p = c.finish();
        assert_eq!(p.pixel(6, 6).unwrap().alpha(), 0);
        assert_eq!(p.pixel(19, 9).unwrap().alpha(), 0);
        assert_eq!(p.pixel(4, 6).unwrap().alpha(), 255);
        assert_eq!(p.pixel(6, 10).unwrap().alpha(), 255);
    }

    #[test]
    fn a_lifted_area_goes_back_where_it_was() {
        let mut c = Canvas::new(20, 12, &Theme::default());
        c.circle(9.0, 6.0, 5.0, INK);
        let area = Rect::new(3.4, 2.0, 9.2, 7.0);
        let tile = c.lift(area);
        let before = c.finish();
        let mut c = Canvas::over(before.clone(), &Theme::default());
        c.flat(Rect::new(4.0, 3.0, 5.0, 4.0), 0.0, SOFT);
        c.stamp(area, &tile);
        assert!(c.finish() == before);
    }
}
