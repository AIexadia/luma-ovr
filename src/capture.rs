//! Reads what is on a monitor. Windows can take this away at any time (a UAC
//! prompt, a resolution change, a full screen game), so it always tries again.

use crate::gfx::{Gfx, Patch, Source, Target};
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
    turn: u32,
}

pub struct Capture {
    output: IDXGIOutput1,
    live: Option<Live>,
    retry_at: Instant,
    cursor: Option<Source>,
    cursor_at: POINT,
    cursor_visible: bool,
    /// What is behind the cursor in `target`, to move it without drawing
    /// the whole monitor again.
    under: Option<Patch>,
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
            under: None,
            has_picture: false,
        })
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
            self.under = None;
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
            Ok(Live { dup, turn })
        }
    }

    fn next_frame(&mut self, gfx: &Gfx) -> Result<bool> {
        let live = self.live.as_ref().expect("checked by the caller");
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        unsafe {
            live.dup.AcquireNextFrame(0, &mut info, &mut resource)?;
            let drawn = (|| -> Result<bool> {
                let before = self.cursor_visible.then_some((self.cursor_at.x, self.cursor_at.y));
                if info.LastMouseUpdateTime != 0 {
                    self.cursor_visible = info.PointerPosition.Visible.as_bool();
                    if self.cursor_visible {
                        self.cursor_at = info.PointerPosition.Position;
                    }
                }
                let reshaped = info.PointerShapeBufferSize > 0;
                if reshaped {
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
                let now = self.cursor_visible.then_some((self.cursor_at.x, self.cursor_at.y));
                let picture = resource.filter(|_| info.LastPresentTime != 0);
                // The mouse is often busy on another monitor.
                if picture.is_none() && (!self.has_picture || before == now && !(reshaped && now.is_some())) {
                    return Ok(false);
                }
                match picture {
                    Some(p) => {
                        self.under = None;
                        gfx.compose(&self.target, &p.cast::<ID3D11Texture2D>()?, live.turn)?;
                        self.has_picture = true;
                    }
                    None => {
                        if let Some(p) = self.under.take() {
                            gfx.restore(&self.target, &p);
                        }
                    }
                }
                if let (Some(image), Some(at)) = (&self.cursor, now) {
                    self.under = gfx.stamp(&self.target, image, at)?;
                }
                gfx.finish();
                Ok(true)
            })();
            live.dup.ReleaseFrame()?;
            drawn
        }
    }
}

fn area(o: &IDXGIOutput1) -> Result<[i32; 4]> {
    let r = unsafe { o.GetDesc()? }.DesktopCoordinates;
    Ok([r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1)])
}
