//! Converts the three Windows cursor formats to ordinary premultiplied BGRA.

pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// One bit per pixel: an AND mask stacked on an XOR mask. `height` counts both.
pub fn from_monochrome(data: &[u8], width: u32, height: u32, pitch: u32) -> CursorImage {
    let (w, h, pitch) = (width as usize, height as usize / 2, pitch as usize);
    let bit = |x: usize, y: usize| data.get(y * pitch + x / 8).is_some_and(|b| b & (0x80 >> (x % 8)) != 0);
    let mut inverts = vec![false; w * h];
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let px = match (bit(x, y), bit(x, y + h)) {
                (false, false) => [0, 0, 0, 255],
                (false, true) => [255; 4],
                (true, false) => [0; 4],
                (true, true) => {
                    inverts[y * w + x] = true;
                    [0, 0, 0, 255]
                }
            };
            out[(y * w + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    outline(&mut out, &inverts, w, h);
    CursorImage { width, height: height / 2, bgra: out }
}

/// Alpha 0 means "replace the screen", 255 means "invert the screen".
pub fn from_masked(data: &[u8], width: u32, height: u32, pitch: u32) -> CursorImage {
    let (w, h) = (width as usize, height as usize);
    let mut inverts = vec![false; w * h];
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let Some(p) = data.get(y * pitch as usize + x * 4..).and_then(|s| s.get(..4)) else { continue };
            let px = if p[3] == 0 {
                [p[0], p[1], p[2], 255]
            } else if p[..3] == [0, 0, 0] {
                [0; 4]
            } else {
                inverts[y * w + x] = true;
                [0, 0, 0, 255]
            };
            out[(y * w + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    outline(&mut out, &inverts, w, h);
    CursorImage { width, height, bgra: out }
}

pub fn from_color(data: &[u8], width: u32, height: u32, pitch: u32) -> CursorImage {
    let (w, h) = (width as usize, height as usize);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let Some(p) = data.get(y * pitch as usize + x * 4..).and_then(|s| s.get(..4)) else { continue };
            let a = p[3] as u16;
            let mul = |c: u8| ((c as u16 * a + 127) / 255) as u8;
            out[(y * w + x) * 4..][..4].copy_from_slice(&[mul(p[0]), mul(p[1]), mul(p[2]), p[3]]);
        }
    }
    CursorImage { width, height, bgra: out }
}

/// Pixels that would invert the screen (a text caret, mostly) are drawn black
/// with a white edge, which reads on any background.
fn outline(out: &mut [u8], inverts: &[bool], w: usize, h: usize) {
    for y in 0..h {
        for x in 0..w {
            if inverts[y * w + x] || out[(y * w + x) * 4 + 3] != 0 {
                continue;
            }
            let near = (y.saturating_sub(1)..(y + 2).min(h))
                .any(|ny| (x.saturating_sub(1)..(x + 2).min(w)).any(|nx| inverts[ny * w + nx]));
            if near {
                out[(y * w + x) * 4..][..4].copy_from_slice(&[255; 4]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monochrome_masks() {
        // One row of 8: black, white, clear, inverted, then clear.
        let img = from_monochrome(&[0b0011_1111, 0b0101_0000], 8, 2, 1);
        let px = |x: usize| &img.bgra[x * 4..x * 4 + 4];
        assert_eq!(img.height, 1);
        assert_eq!(px(0), [0, 0, 0, 255]);
        assert_eq!(px(1), [255; 4]);
        assert_eq!(px(2), [255; 4], "edge of the inverted pixel");
        assert_eq!(px(3), [0, 0, 0, 255]);
        assert_eq!(px(6), [0; 4]);
    }

    #[test]
    fn color_is_premultiplied_and_short_data_is_safe() {
        let img = from_color(&[255, 100, 0, 128], 2, 1, 8);
        assert_eq!(img.bgra, [128, 50, 0, 128, 0, 0, 0, 0]);
    }
}
