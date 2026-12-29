//! Pictures from the clipboard, for a reply in Discord.

use tiny_skia::{FilterQuality, IntSize, Pixmap, PixmapPaint, Transform};

/// Discord takes up to 20 MB from everybody. Some room, as it packs the
/// picture again.
const HEAVIEST: usize = 15 << 20;
/// Pixels along the side of the small square one.
pub const THUMB: u32 = 96;

/// The middle of a picture, small, as red, green, blue and alpha.
#[derive(Debug, PartialEq, Eq)]
pub struct Thumb(pub Vec<u8>);

/// What the clipboard gave for a reply.
#[derive(Clone, Debug, PartialEq)]
pub enum Grab {
    Text(String),
    Picture(std::sync::Arc<Thumb>),
    Nothing,
}

/// A picture ready for the clipboard, in the two ways programs ask for it.
pub struct Picture {
    pub png: Vec<u8>,
    pub dib: Vec<u8>,
    pub thumb: Thumb,
}

impl Picture {
    /// From what is on the clipboard: a PNG file, or a bitmap without its file
    /// header.
    pub fn read(png: Option<Vec<u8>>, dib: Option<Vec<u8>>) -> Option<Picture> {
        let whole = png.and_then(|b| Some((Pixmap::decode_png(&b).ok()?, b)));
        let (mut map, mut png) = match whole {
            Some(found) => found,
            None => {
                let map = read_dib(&dib?)?;
                let png = map.encode_png().ok()?;
                (map, png)
            }
        };
        while png.len() > HEAVIEST {
            let by = (HEAVIEST as f32 / png.len() as f32).sqrt().min(0.95) * 0.95;
            map = scaled(&map, (map.width() as f32 * by) as u32, (map.height() as f32 * by) as u32)?;
            png = map.encode_png().ok()?;
        }
        Some(Picture { dib: write_dib(&map), thumb: thumb(&map)?, png })
    }
}

/// Halves it as often as possible first, so that nothing is skipped.
fn scaled(from: &Pixmap, w: u32, h: u32) -> Option<Pixmap> {
    let (w, h) = (w.max(1), h.max(1));
    let mut map = from.clone();
    loop {
        let (nw, nh) = ((map.width() / 2).max(w), (map.height() / 2).max(h));
        let mut next = Pixmap::new(nw, nh)?;
        let by = Transform::from_scale(nw as f32 / map.width() as f32, nh as f32 / map.height() as f32);
        next.draw_pixmap(0, 0, map.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() }, by, None);
        map = next;
        if (nw, nh) == (w, h) {
            return Some(map);
        }
    }
}

fn thumb(map: &Pixmap) -> Option<Thumb> {
    let side = map.width().min(map.height());
    let mut middle = Pixmap::new(side, side)?;
    let (x, y) = ((map.width() - side) / 2, (map.height() - side) / 2);
    middle.draw_pixmap(-(x as i32), -(y as i32), map.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let small = scaled(&middle, THUMB, THUMB)?;
    Some(Thumb(small.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue(), 255]).collect()))
}

/// Reads the bitmaps that programs put on the clipboard: 24 or 32 bits, with
/// the usual order of colors.
fn read_dib(b: &[u8]) -> Option<Pixmap> {
    let long = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let head = long(0)? as usize;
    let (w, tall) = (long(4)?, long(8)? as i32);
    let h = tall.unsigned_abs();
    let bits = long(12)? >> 16;
    let packing = long(16)?;
    if head < 40 || w == 0 || h == 0 || w > 1 << 15 || h > 1 << 15 || !matches!((bits, packing), (24, 0) | (32, 0 | 3)) {
        return None;
    }
    let mut at = head;
    if packing == 3 {
        // Where each color is, after the short header or inside the long ones.
        if (long(40)?, long(44)?, long(48)?) != (0xff0000, 0xff00, 0xff) {
            return None;
        }
        at += if head == 40 { 12 } else { 0 };
    }
    at += long(32)? as usize * 4;
    let each = bits as usize / 8;
    let row = (w as usize * each).next_multiple_of(4);
    let px = b.get(at..at + row * h as usize)?;
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        // The lowest row comes first, unless the height is negative.
        let y = if tall > 0 { h as usize - 1 - y } else { y };
        out.extend(px[y * row..][..w as usize * each].chunks_exact(each).flat_map(|p| [p[2], p[1], p[0], 255]));
    }
    Pixmap::from_vec(out, IntSize::from_wh(w, h)?)
}

fn write_dib(map: &Pixmap) -> Vec<u8> {
    let (w, h) = (map.width(), map.height());
    let row = (w as usize * 3).next_multiple_of(4);
    let size = row * h as usize;
    let mut out = Vec::with_capacity(40 + size);
    for n in [40, w, h, 24 << 16 | 1, 0, size as u32, 0, 0, 0, 0] {
        out.extend(n.to_le_bytes());
    }
    for line in map.pixels().chunks_exact(w as usize).rev() {
        out.extend(line.iter().flat_map(|p| [p.blue(), p.green(), p.red()]));
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32) -> Pixmap {
        let px = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 200, 255]).collect();
        Pixmap::from_vec(px, IntSize::from_wh(w, h).unwrap()).unwrap()
    }

    #[test]
    fn bitmaps_come_back_as_they_were() {
        for w in 5..9 {
            let map = sample(w, 3);
            assert!(read_dib(&write_dib(&map)).unwrap() == map);
        }
        // From the top down, 32 bits, with the colors' places given.
        let map = sample(4, 2);
        let mut b: Vec<u8> = [40, 4, -2i32 as u32, 32 << 16 | 1, 3, 0, 0, 0, 0, 0, 0xff0000, 0xff00, 0xff].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
        b.extend(map.pixels().iter().flat_map(|p| [p.blue(), p.green(), p.red(), 0]));
        assert!(read_dib(&b).unwrap() == map);
        for len in 0..b.len() {
            assert!(read_dib(&b[..len]).is_none(), "cut short");
        }
    }

    #[test]
    fn a_picture_is_read_either_way() {
        let map = sample(300, 200);
        let png = map.encode_png().unwrap();
        for (p, d) in [(Some(png.clone()), None), (None, Some(write_dib(&map))), (Some(vec![1, 2]), Some(write_dib(&map)))] {
            let got = Picture::read(p, d).unwrap();
            assert!(Pixmap::decode_png(&got.png).unwrap() == map && got.dib == write_dib(&map));
            assert_eq!(got.thumb.0.len() as u32, THUMB * THUMB * 4);
        }
        assert!(Picture::read(None, Some(vec![0; 60])).is_none() && Picture::read(None, None).is_none());
    }
}
