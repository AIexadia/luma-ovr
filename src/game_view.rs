//! The game's own window on the desktop as a picture of what the headset shows,
//! without overlays in it. `lineup` finds out which part of the view it has.

use crate::camera::Mirror;
use crate::gfx::{Cutout, Gfx};
use crate::vr::Vr;
use crate::window::{inside, of_process, WindowCapture};
use glam::{Mat3, Vec2, Vec3};
use luma_ovr::lineup::{Fit, Grey, Pair, Verdict, EYE, WINDOW};
use luma_ovr::photo::Eye;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;

/// Frames the graphics card gets before a copy is fetched from it.
const COPIED: u32 = 4;
/// Seconds to find a fit in, or to go without a new picture.
const PATIENCE: f32 = 2.5;
/// Seconds between checks that it still fits, and how many may fail in a row.
/// Something large in front, or a fast turn, can spoil a few.
const CHECK: f32 = 1.0;
const MISSES: u32 = 5;

/// Which window it was, how large, and what fitted. Saves the search.
#[derive(Clone, Copy, PartialEq)]
pub struct Known {
    pub process: u32,
    pub size: (u32, u32),
    pub fit: Fit,
}

enum Check {
    Copying { view: Cutout, window: Cutout, part: [f32; 4], frames: u32 },
    Comparing(Receiver<Verdict>),
}

pub struct GameView {
    process: u32,
    capture: WindowCapture,
    picture: Option<(ID3D11ShaderResourceView, (u32, u32))>,
    fit: Option<Fit>,
    check: Option<Check>,
    misses: u32,
    /// Seconds since the last check, the last new picture, and since it began
    /// looking for a fit.
    rested: f32,
    quiet: f32,
    looking: f32,
}

/// What the zoom draws from.
pub struct Seen<'a> {
    pub picture: &'a ID3D11ShaderResourceView,
    pub size: (u32, u32),
    /// Which eye's view it is.
    pub left: bool,
    /// From that eye's picture to this one, and where in this one the game is.
    pub to: Mat3,
    pub within: [f32; 4],
}

impl GameView {
    /// Err says why there is none.
    pub fn open(vr: &Vr, gfx: &Gfx) -> Result<GameView, String> {
        let process = vr.scene().process_id().ok_or("no game is running")?;
        let window = of_process(process).ok_or("the game has no window")?;
        let capture = WindowCapture::new(gfx, window).map_err(|e| format!("the game's window cannot be read: {e}"))?;
        Ok(GameView { process, capture, picture: None, fit: None, check: None, misses: 0, rested: CHECK, quiet: 0.0, looking: 0.0 })
    }

    #[cfg(test)]
    pub fn size(&self) -> Option<(u32, u32)> {
        self.picture.as_ref().map(|p| p.1)
    }

    /// Once a frame. None until it is known to fit. `eyes` are left and right,
    /// `mirror` is the left one's. `cover` goes from its picture to the zoom's
    /// window, which hides what is behind it.
    pub fn tick(&mut self, gfx: &Gfx, mirror: &Mirror, eyes: [Eye; 2], cover: Option<Mat3>, known: &mut Option<Known>, dt: f32) -> Result<Option<Seen<'_>>, String> {
        let text = |e: windows::core::Error| e.to_string();
        self.quiet += dt;
        if self.capture.update(gfx).map_err(text)? {
            self.quiet = 0.0;
            if let Some(t) = &self.capture.target {
                if self.picture.as_ref().is_none_or(|p| p.1 != t.size) {
                    self.picture = Some((gfx.view(t).map_err(text)?, t.size));
                    self.fit = known.filter(|k| (k.process, k.size) == (self.process, t.size)).map(|k| k.fit);
                    (self.check, self.misses, self.rested, self.looking) = (None, 0, CHECK, 0.0);
                }
            }
        }
        if self.quiet > PATIENCE {
            return Err("the game's window stands still".into());
        }
        let (Some((picture, size)), Some(within)) = (&self.picture, inside(self.capture.window)) else { return Ok(None) };
        let size = *size;
        let shape = |s: (u32, u32), w: [f32; 4]| s.1 as f32 * (w[3] - w[1]) / (s.0 as f32 * (w[2] - w[0]));
        let (view, eye, light) = mirror.look()?;

        self.rested += dt;
        let mut verdict = None;
        self.check = match self.check.take() {
            None if self.rested >= CHECK || self.fit.is_none() => {
                self.rested = 0.0;
                let side = EYE as u32 * 4;
                let tall = |s: (u32, u32), wide: u32| (wide * s.1 / s.0).max(16);
                Some(Check::Copying {
                    view: gfx.keep(&view, light, (side, tall(eye, side))).map_err(text)?,
                    window: gfx.keep(picture, false, (WINDOW as u32 * 6, tall(size, WINDOW as u32 * 6))).map_err(text)?,
                    part: within,
                    frames: 0,
                })
            }
            None => None,
            Some(Check::Copying { view, window, part, frames }) if frames >= COPIED => {
                let (a, b) = (gfx.fetch(&view).map_err(text)?, gfx.fetch(&window).map_err(text)?);
                let (tell, told) = channel();
                let fit = self.fit;
                std::thread::spawn(move || {
                    let view = Grey::new(&a, view.size, [0.0, 0.0, 1.0, 1.0], EYE);
                    let window = Grey::new(&b, window.size, part, WINDOW);
                    let hidden = |uv: Vec2| {
                        cover.is_some_and(|c| {
                            let p = c * uv.extend(1.0);
                            let at = Vec2::new(p.x, p.y) / p.z - 0.5;
                            at.abs().max_element() < 0.56
                        })
                    };
                    let _ = tell.send(Pair { window: &window, view: &view, eyes, hidden: &hidden }.find(fit));
                });
                Some(Check::Comparing(told))
            }
            Some(Check::Copying { view, window, part, frames }) => Some(Check::Copying { view, window, part, frames: frames + 1 }),
            Some(Check::Comparing(told)) => match told.try_recv() {
                Err(TryRecvError::Empty) => Some(Check::Comparing(told)),
                Err(TryRecvError::Disconnected) => None,
                Ok(v) => {
                    verdict = Some(v);
                    None
                }
            },
        };
        match verdict {
            Some(Verdict::Fits(fit)) => {
                self.misses = 0;
                if self.fit.replace(fit) != Some(fit) {
                    crate::log(&format!("zoom: the game's window of {size:?} shows {:.0}% of the {} eye's view", fit.share * 100.0, if fit.left { "left" } else { "right" }));
                    *known = Some(Known { process: self.process, size, fit });
                }
            }
            Some(Verdict::Differs) => self.misses += 1,
            Some(Verdict::Unsure) | None => {}
        }
        let Some(fit) = self.fit else {
            self.looking += dt;
            return if self.looking > PATIENCE { Err("the game's window shows something else".into()) } else { Ok(None) };
        };
        if self.misses >= MISSES {
            *known = None;
            return Err("the game's window no longer shows the same".into());
        }
        let [l, t, r, b] = within;
        let place = Mat3::from_cols(Vec3::new(r - l, 0.0, 0.0), Vec3::new(0.0, b - t, 0.0), Vec3::new(l, t, 1.0));
        let to = place * fit.in_window(shape(eye, [0.0, 0.0, 1.0, 1.0]), shape(size, within));
        Ok(Some(Seen { picture, size, left: fit.left, to, within }))
    }
}
