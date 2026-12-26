//! Reads what is on a monitor. Windows can take this away at any time (a UAC
//! prompt, a resolution change, a full screen game), so it always tries again.

use crate::gfx::{Gfx, Source, Target};
use std::time::{Duration, Instant};
use vr_overlay::cursor;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

/// The monitors on one graphics adapter, left to right.
pub fn monitors(adapter: &IDXGIAdapter1) -> Vec<IDXGIOutput1> {
    let mut found: Vec<(RECT, IDXGIOutput1)> = (0..)
        .map_while(|i| unsafe { adapter.EnumOutputs(i) }.ok())
        .filter_map(|o| {
            let d = unsafe { o.GetDesc() }.ok()?;
            d.AttachedToDesktop.as_bool().then_some((d.DesktopCoordinates, o.cast().ok()?))
        })
        .collect();
    found.sort_by_key(|(r, _)| (r.left, r.top));
    found.into_iter().map(|(_, o)| o).collect()
}

struct Live {
    dup: IDXGIOutputDuplication,
    screen: Source,
    turn: u32,
}

pub struct Capture {
    output: IDXGIOutput1,
    live: Option<Live>,
    retry_at: Instant,
    cursor: Option<Source>,
    cursor_at: POINT,
    cursor_visible: bool,
    has_picture: bool,
    /// Left, top, width, height on the virtual desktop.
    pub area: [i32; 4],
    pub target: Target,
}

impl Capture {
    pub fn new(gfx: &Gfx, output: IDXGIOutput1) -> Result<Capture> {
        let area = area(&output)?;
        Ok(Capture {
            target: gfx.target((area[2] as u32, area[3] as u32))?,
            output,
            area,
            live: None,
            retry_at: Instant::now(),
            cursor: None,
            cursor_at: POINT::default(),
            cursor_visible: false,
            has_picture: false,
        })
    }

    pub fn aspect(&self) -> f32 {
        self.area[3] as f32 / self.area[2] as f32
    }

    /// There has been a picture. It stays up while Windows refuses new ones.
    pub fn ready(&self) -> bool {
        self.has_picture
    }

    /// Fetches the newest picture. True if `target` changed.
    pub fn update(&mut self, gfx: &Gfx) -> bool {
        if self.live.is_none() {
            if Instant::now() < self.retry_at {
                return false;
            }
            match self.connect(gfx) {
                Ok(l) => self.live = Some(l),
                Err(e) => {
                    crate::log_once("capture", &format!("monitor not readable yet: {e}"));
                    self.retry_at = Instant::now() + Duration::from_millis(400);
                    return false;
                }
            }
        }
        match self.next_frame(gfx) {
            Ok(changed) => changed,
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => false,
            Err(e) => {
                crate::log_once("frame", &format!("monitor lost, reconnecting: {e}"));
                self.live = None;
                self.retry_at = Instant::now() + Duration::from_millis(100);
                false
            }
        }
    }

    fn connect(&mut self, gfx: &Gfx) -> Result<Live> {
        let now = area(&self.output)?;
        if now != self.area {
            self.target = gfx.target((now[2] as u32, now[3] as u32))?;
            self.area = now;
            self.has_picture = false;
        }
        unsafe {
            let dup = self.output.DuplicateOutput(&gfx.device)?;
            let d = dup.GetDesc();
            let turn = match d.Rotation {
                DXGI_MODE_ROTATION_ROTATE90 => 1,
                DXGI_MODE_ROTATION_ROTATE180 => 2,
                DXGI_MODE_ROTATION_ROTATE270 => 3,
                _ => 0,
            };
            let (w, h) = (self.area[2] as u32, self.area[3] as u32);
            let size = if turn % 2 == 1 { (h, w) } else { (w, h) };
            Ok(Live { dup, screen: gfx.source(size, DXGI_FORMAT_B8G8R8A8_UNORM, None)?, turn })
        }
    }

    fn next_frame(&mut self, gfx: &Gfx) -> Result<bool> {
        let live = self.live.as_ref().expect("checked by the caller");
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        unsafe {
            live.dup.AcquireNextFrame(0, &mut info, &mut resource)?;
            let copied = (|| -> Result<()> {
                if info.LastPresentTime != 0 {
                    if let Some(r) = &resource {
                        let frame: ID3D11Texture2D = r.cast()?;
                        gfx.ctx.CopyResource(&live.screen.texture, &frame);
                        self.has_picture = true;
                    }
                }
                if info.LastMouseUpdateTime != 0 {
                    self.cursor_visible = info.PointerPosition.Visible.as_bool();
                    if self.cursor_visible {
                        self.cursor_at = info.PointerPosition.Position;
                    }
                }
                if info.PointerShapeBufferSize > 0 {
                    let mut data = vec![0u8; info.PointerShapeBufferSize as usize];
                    let (mut used, mut shape) = (0, DXGI_OUTDUPL_POINTER_SHAPE_INFO::default());
                    live.dup.GetFramePointerShape(data.len() as u32, data.as_mut_ptr() as _, &mut used, &mut shape)?;
                    let make = match DXGI_OUTDUPL_POINTER_SHAPE_TYPE(shape.Type as i32) {
                        DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME => cursor::from_monochrome,
                        DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR => cursor::from_masked,
                        _ => cursor::from_color,
                    };
                    self.cursor = Some(gfx.cursor(&make(&data, shape.Width, shape.Height, shape.Pitch))?);
                }
                Ok(())
            })();
            live.dup.ReleaseFrame()?;
            copied?;
        }
        if !self.has_picture {
            return Ok(false);
        }
        let at = (self.cursor_at.x, self.cursor_at.y);
        let cursor = self.cursor.as_ref().filter(|_| self.cursor_visible).map(|c| (c, at));
        gfx.compose(&self.target, &live.screen, live.turn, cursor);
        Ok(true)
    }
}

fn area(o: &IDXGIOutput1) -> Result<[i32; 4]> {
    let r = unsafe { o.GetDesc()? }.DesktopCoordinates;
    Ok([r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1)])
}
