//! Direct3D: turns a captured monitor and the app's own drawings into textures
//! SteamVR can show.

use std::cell::RefCell;
use std::ffi::c_void;
use tiny_skia::Pixmap;
use windows::core::{s, Interface, Result, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use luma_ovr::cursor::CursorImage;

const SHADER: &str = r#"
cbuffer C : register(b0) { float2 size; float radius; uint turn; float4 photo[3]; float4 lens; float4 within; };
Texture2D tex : register(t0);
SamplerState smp : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD; };

V vs(uint id : SV_VertexID) {
    V v;
    v.uv = float2(id & 1, id >> 1);
    v.pos = float4(v.uv.x * 2 - 1, 1 - v.uv.y * 2, 0, 1);
    return v;
}

// Undo the rotation of a turned monitor: turn counts quarter turns clockwise.
float2 unturn(float2 p) {
    if (turn == 1) return float2(p.y, 1 - p.x);
    if (turn == 2) return 1 - p;
    if (turn == 3) return float2(1 - p.y, p.x);
    return p;
}

float4 screen(V v) : SV_Target {
    float3 c = tex.Sample(smp, unturn(v.uv)).rgb;
    float2 q = abs(v.uv - 0.5) * size - size * 0.5 + radius;
    float d = length(max(q, 0)) + min(max(q.x, q.y), 0) - radius;
    float inside = saturate(0.5 - d);
    float edge = saturate(d + 3) * lerp(0.45, 0.12, v.uv.y);
    return float4(lerp(c, 1, edge) * inside, inside);
}

// The part of an eye's view inside the picture frame, straightened out.
// photo[0].w is 1 if the view holds light rather than ready-made colours.
float4 photograph(V v) : SV_Target {
    float3 p = photo[0].xyz * v.uv.x + photo[1].xyz * v.uv.y + photo[2].xyz;
    float2 at = p.xy / p.z;
    if (any(at < 0) || any(at > 1)) return float4(0, 0, 0, 1);
    float3 c = saturate(tex.Sample(smp, at).rgb);
    if (photo[0].w > 0) c = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055;
    return float4(c, 1);
}

// The zoom's window. lens.xy is the size of the view the enlarged part comes from.
float4 scope(V v) : SV_Target {
    float2 q = abs(v.uv - 0.5) * size - size * 0.5 + 1 + radius;
    float d = length(max(q, 0)) + min(max(q.x, q.y), 0) - radius;
    float inside = saturate(0.5 - d);
    float3 p = photo[0].xyz * v.uv.x + photo[1].xyz * v.uv.y + photo[2].xyz;
    float2 at = p.xy / p.z * lens.xy;
    // Catmull-Rom: smoother than straight lines between pixels, and sharper.
    float2 mid = floor(at - 0.5) + 0.5;
    float2 f = at - mid;
    float2 w0 = f * (-0.5 + f * (1 - 0.5 * f));
    float2 w1 = 1 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 x[3] = { (mid - 1) / lens.xy, (mid + w2 / w12) / lens.xy, (mid + 2) / lens.xy };
    float2 w[3] = { w0, w12, w3 };
    float3 c = 0;
    [unroll] for (int i = 0; i < 3; i++)
        [unroll] for (int j = 0; j < 3; j++)
            c += tex.SampleLevel(smp, float2(x[i].x, x[j].y), 0).rgb * w[i].x * w[j].y;
    c = saturate(c);
    if (any(at < within.xy * lens.xy) || any(at > within.zw * lens.xy)) c = 0.004;
    if (photo[0].w > 0) c = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055;
    float edge = saturate(d + 4) * 0.4;
    return float4(lerp(c, 1, edge) * inside, inside);
}

float4 picture(V v) : SV_Target { return tex.Sample(smp, v.uv); }
"#;

#[repr(C)]
#[derive(Default)]
struct Constants {
    size: [f32; 2],
    radius: f32,
    turn: u32,
    photo: [[f32; 4]; 3],
    lens: [f32; 4],
    within: [f32; 4],
}

pub struct Gfx {
    pub device: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    screen: ID3D11PixelShader,
    picture: ID3D11PixelShader,
    photograph: ID3D11PixelShader,
    scope: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    constants: ID3D11Buffer,
}

pub struct Target {
    pub texture: ID3D11Texture2D,
    rtv: ID3D11RenderTargetView,
    pub size: (u32, u32),
    /// Where drawings are sent to first, kept so that a redraw is only a copy.
    upload: RefCell<Option<Source>>,
}

impl Target {
    pub fn raw(&self) -> *mut c_void {
        self.texture.as_raw()
    }
}

/// A texture the app draws from.
pub struct Source {
    pub texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    pub size: (u32, u32),
}

/// A piece of a target from before something was drawn there.
pub struct Patch {
    under: Source,
    at: (u32, u32),
}

fn compile(entry: PCSTR, model: PCSTR) -> Result<ID3DBlob> {
    let (mut code, mut errors) = (None, None);
    let r = unsafe {
        D3DCompile(SHADER.as_ptr() as _, SHADER.len(), None, None, None, entry, model, 0, 0, &mut code, Some(&mut errors))
    };
    if let (Err(_), Some(e)) = (&r, &errors) {
        let e: &ID3DBlob = e;
        let text = unsafe { std::slice::from_raw_parts(e.GetBufferPointer() as *const u8, e.GetBufferSize()) };
        crate::log(&format!("shader: {}", String::from_utf8_lossy(text)));
    }
    r?;
    Ok(code.expect("a compiled shader"))
}

fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

fn desc(size: (u32, u32), format: DXGI_FORMAT, bind: D3D11_BIND_FLAG, shared: bool) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: if shared { D3D11_RESOURCE_MISC_SHARED.0 as u32 } else { 0 },
    }
}

impl Gfx {
    pub fn new(adapter: &IDXGIAdapter1) -> Result<Gfx> {
        let (mut device, mut ctx) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
            let (device, ctx) = (device.expect("a device"), ctx.expect("a context"));
            let (mut vs, mut screen, mut picture, mut photograph, mut scope) = (None, None, None, None, None);
            device.CreateVertexShader(bytes(&compile(s!("vs"), s!("vs_4_0"))?), None, Some(&mut vs))?;
            device.CreatePixelShader(bytes(&compile(s!("screen"), s!("ps_4_0"))?), None, Some(&mut screen))?;
            device.CreatePixelShader(bytes(&compile(s!("picture"), s!("ps_4_0"))?), None, Some(&mut picture))?;
            device.CreatePixelShader(bytes(&compile(s!("photograph"), s!("ps_4_0"))?), None, Some(&mut photograph))?;
            device.CreatePixelShader(bytes(&compile(s!("scope"), s!("ps_4_0"))?), None, Some(&mut scope))?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            // Premultiplied "over".
            let mut b = D3D11_BLEND_DESC::default();
            b.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            device.CreateBlendState(&b, Some(&mut blend))?;
            let mut constants = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Constants>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            Ok(Gfx {
                vs: vs.expect("a shader"),
                screen: screen.expect("a shader"),
                picture: picture.expect("a shader"),
                photograph: photograph.expect("a shader"),
                scope: scope.expect("a shader"),
                sampler: sampler.expect("a sampler"),
                blend: blend.expect("a blend state"),
                constants: constants.expect("a buffer"),
                device,
                ctx,
            })
        }
    }

    /// False once the graphics driver has reset and everything must be rebuilt.
    pub fn alive(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_ok()
    }

    pub fn target(&self, size: (u32, u32)) -> Result<Target> {
        unsafe {
            let d = desc(size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, true);
            let mut texture = None;
            self.device.CreateTexture2D(&d, None, Some(&mut texture))?;
            let texture = texture.expect("a texture");
            let mut rtv = None;
            self.device.CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
            Ok(Target { texture, rtv: rtv.expect("a view"), size, upload: RefCell::default() })
        }
    }

    pub fn source(&self, size: (u32, u32), format: DXGI_FORMAT, data: Option<&[u8]>) -> Result<Source> {
        unsafe {
            let init = data.map(|d| {
                assert_eq!(d.len(), size.0 as usize * size.1 as usize * 4);
                D3D11_SUBRESOURCE_DATA { pSysMem: d.as_ptr() as _, SysMemPitch: size.0 * 4, SysMemSlicePitch: 0 }
            });
            let mut texture = None;
            let d = desc(size, format, D3D11_BIND_SHADER_RESOURCE, false);
            self.device.CreateTexture2D(&d, init.as_ref().map(|i| i as *const _), Some(&mut texture))?;
            let texture = texture.expect("a texture");
            let mut view = None;
            self.device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
            Ok(Source { texture, view: view.expect("a view"), size })
        }
    }

    fn draw(&self, to: &Target, ps: &ID3D11PixelShader, from: &ID3D11ShaderResourceView, view: D3D11_VIEWPORT, k: Constants, blend: bool) {
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.constants, 0, None, &k as *const _ as _, 0, 0);
            c.OMSetRenderTargets(Some(&[Some(to.rtv.clone())]), None);
            c.OMSetBlendState(if blend { Some(&self.blend) } else { None }, None, u32::MAX);
            c.RSSetViewports(Some(&[view]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(ps, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(from.clone())]));
            c.Draw(4, 0);
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
        }
    }

    /// Draws a monitor or window with rounded, lit edges. `from` is Windows'
    /// own picture, read where it is: copying it first would double the work.
    pub fn compose(&self, to: &Target, from: &ID3D11Texture2D, turn: u32) -> Result<()> {
        let (w, h) = (to.size.0 as f32, to.size.1 as f32);
        let k = Constants { size: [w, h], radius: h.min(w) * 0.022, turn, ..Default::default() };
        let mut view = None;
        if unsafe { self.device.CreateShaderResourceView(from, None, Some(&mut view)) }.is_err() {
            crate::log_once("copy", "pictures of a screen can only be read from a copy, which is slower");
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { from.GetDesc(&mut d) };
            let copy = self.source((d.Width, d.Height), d.Format, None)?;
            unsafe { self.ctx.CopyResource(&copy.texture, from) };
            view = Some(copy.view);
        }
        self.draw(to, &self.screen, &view.expect("a view"), full(to.size), k, false);
        Ok(())
    }

    /// Draws a mouse cursor, and returns what was under it.
    pub fn stamp(&self, to: &Target, image: &Source, (x, y): (i32, i32)) -> Result<Option<Patch>> {
        let (w, h) = (image.size.0 as i32, image.size.1 as i32);
        let (left, top) = (x.max(0), y.max(0));
        let (right, bottom) = ((x + w).min(to.size.0 as i32), (y + h).min(to.size.1 as i32));
        if right <= left || bottom <= top {
            return Ok(None);
        }
        let part = D3D11_BOX { left: left as u32, top: top as u32, front: 0, right: right as u32, bottom: bottom as u32, back: 1 };
        let under = self.source((part.right - part.left, part.bottom - part.top), DXGI_FORMAT_B8G8R8A8_UNORM, None)?;
        unsafe { self.ctx.CopySubresourceRegion(&under.texture, 0, 0, 0, 0, &to.texture, 0, Some(&part)) };
        let view = D3D11_VIEWPORT { TopLeftX: x as f32, TopLeftY: y as f32, ..full(image.size) };
        self.draw(to, &self.picture, &image.view, view, Constants::default(), true);
        Ok(Some(Patch { under, at: (part.left, part.top) }))
    }

    /// Takes a cursor away again.
    pub fn restore(&self, to: &Target, p: &Patch) {
        unsafe { self.ctx.CopySubresourceRegion(&to.texture, 0, p.at.0, p.at.1, 0, &p.under.texture, 0, None) };
    }

    /// Sends off what was drawn, so that SteamVR can read it.
    pub fn finish(&self) {
        unsafe { self.ctx.Flush() };
    }

    pub fn cursor(&self, c: &CursorImage) -> Result<Source> {
        self.source((c.width, c.height), DXGI_FORMAT_B8G8R8A8_UNORM, Some(&c.bgra))
    }

    /// Copies one of the app's own drawings into a texture SteamVR can read.
    pub fn show(&self, to: &Target, p: &Pixmap) -> Result<()> {
        let size = (p.width(), p.height());
        let mut upload = to.upload.borrow_mut();
        let from = match &*upload {
            Some(s) if s.size == size => {
                unsafe { self.ctx.UpdateSubresource(&s.texture, 0, None, p.data().as_ptr() as _, size.0 * 4, 0) };
                s
            }
            _ => upload.insert(self.source(size, DXGI_FORMAT_R8G8B8A8_UNORM, Some(p.data()))?),
        };
        let view = D3D11_VIEWPORT { Width: to.size.0 as f32, Height: to.size.1 as f32, MaxDepth: 1.0, ..Default::default() };
        let k = Constants::default();
        self.draw(to, &self.picture, &from.view, view, k, false);
        unsafe { self.ctx.Flush() };
        Ok(())
    }
}

/// A small part of a screen's picture.
pub struct Cutout {
    texture: ID3D11Texture2D,
    pub size: (u32, u32),
}

/// Its size in pixels, where Windows draws things at normal size.
const CUTOUT: (f32, f32) = (168.0, 112.0);

/// Taking pictures of the headset's view.
impl Gfx {
    /// Draws the zoom's window from a picture of `size` pixels. Outside of
    /// `within` (left, top, right, bottom) there is nothing to see.
    pub fn magnify(&self, to: &Target, eye: &ID3D11ShaderResourceView, size: (u32, u32), light: bool, part: &glam::Mat3, within: Option<[f32; 4]>) {
        let whole = [to.size.0 as f32, to.size.1 as f32];
        let row = |v: glam::Vec3, w: f32| [v.x, v.y, v.z, w];
        let k = Constants {
            size: whole,
            radius: whole[1] * 0.06,
            photo: [row(part.x_axis, light as u32 as f32), row(part.y_axis, 0.0), row(part.z_axis, 0.0)],
            lens: [size.0 as f32, size.1 as f32, 0.0, 0.0],
            within: within.unwrap_or([-9.0, -9.0, 9.0, 9.0]),
            ..Default::default()
        };
        self.draw(to, &self.scope, eye, full(to.size), k, false);
    }

    /// Cuts `window` out of an eye's view. `light` says the view's values are
    /// light, as the graphics card returns for sRGB and HDR textures.
    pub fn develop(&self, to: &Target, eye: &ID3D11ShaderResourceView, window: &glam::Mat3, light: bool) {
        let row = |v: glam::Vec3, w: f32| [v.x, v.y, v.z, w];
        let photo = [row(window.x_axis, light as u32 as f32), row(window.y_axis, 0.0), row(window.z_axis, 0.0)];
        self.draw(to, &self.photograph, eye, full(to.size), Constants { photo, ..Default::default() }, false);
    }

    /// Keeps the part of a screen's picture around a spot, to look at later.
    pub fn cut_out(&self, t: &Target, uv: glam::Vec2, scale: f32) -> Result<Cutout> {
        let part = |t: f32, most: u32, size: f32| {
            let size = ((size * scale) as u32).clamp(1, most);
            let from = (t.clamp(0.0, 1.0) * most as f32 - size as f32 / 2.0).clamp(0.0, (most - size) as f32) as u32;
            (from, size)
        };
        let ((x, w), (y, h)) = (part(uv.x, t.size.0, CUTOUT.0), part(uv.y, t.size.1, CUTOUT.1));
        let texture = self.readable((w, h))?;
        let part = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
        unsafe { self.ctx.CopySubresourceRegion(&texture, 0, 0, 0, 0, &t.texture, 0, Some(&part)) };
        Ok(Cutout { texture, size: (w, h) })
    }

    pub fn look_at(&self, c: &Cutout) -> Result<Option<Pixmap>> {
        let px = self.pixels(&c.texture, c.size)?;
        Ok(tiny_skia::IntSize::from_wh(c.size.0, c.size.1).and_then(|s| Pixmap::from_vec(px, s)))
    }

    /// A smaller copy with the same rounded, lit edges as the screens.
    pub fn print(&self, photo: &Target, most: u32) -> Result<Target> {
        let (w, h) = photo.size;
        let scale = (most as f32 / w.max(h) as f32).min(1.0);
        let small = |v: u32| ((v as f32 * scale) as u32).max(8);
        let to = self.target((small(w), small(h)))?;
        let mut view = None;
        unsafe { self.device.CreateShaderResourceView(&photo.texture, None, Some(&mut view))? };
        let size = [to.size.0 as f32, to.size.1 as f32];
        let k = Constants { size, radius: size[0].min(size[1]) * 0.05, ..Default::default() };
        self.draw(&to, &self.screen, &view.expect("a view"), full(to.size), k, false);
        unsafe { self.ctx.Flush() };
        Ok(to)
    }

    /// For drawing from a target.
    pub fn view(&self, t: &Target) -> Result<ID3D11ShaderResourceView> {
        let mut view = None;
        unsafe { self.device.CreateShaderResourceView(&t.texture, None, Some(&mut view))? };
        Ok(view.expect("a view"))
    }

    /// A small copy of a picture. Fetched a few frames later with `fetch`,
    /// nobody has to wait for the graphics card.
    pub fn keep(&self, from: &ID3D11ShaderResourceView, light: bool, size: (u32, u32)) -> Result<Cutout> {
        let small = self.target(size)?;
        self.develop(&small, from, &glam::Mat3::IDENTITY, light);
        let texture = self.readable(size)?;
        unsafe { self.ctx.CopyResource(&texture, &small.texture) };
        Ok(Cutout { texture, size })
    }

    pub fn fetch(&self, c: &Cutout) -> Result<Vec<u8>> {
        self.pixels(&c.texture, c.size)
    }

    /// Fetches a target's pixels, as solid RGBA. Waits for the graphics card.
    pub fn read(&self, t: &Target) -> Result<Vec<u8>> {
        let copy = self.readable(t.size)?;
        unsafe { self.ctx.CopyResource(&copy, &t.texture) };
        self.pixels(&copy, t.size)
    }

    /// A texture whose pixels the app can fetch.
    fn readable(&self, size: (u32, u32)) -> Result<ID3D11Texture2D> {
        let d = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc(size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0), false)
        };
        let mut copy = None;
        unsafe { self.device.CreateTexture2D(&d, None, Some(&mut copy))? };
        Ok(copy.expect("a texture"))
    }

    fn pixels(&self, copy: &ID3D11Texture2D, size: (u32, u32)) -> Result<Vec<u8>> {
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut out = Vec::with_capacity(size.0 as usize * size.1 as usize * 4);
            for y in 0..size.1 as usize {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), size.0 as usize * 4);
                out.extend(row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]));
            }
            self.ctx.Unmap(copy, 0);
            Ok(out)
        }
    }
}

fn full(size: (u32, u32)) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use luma_ovr::cursor;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    pub fn read(g: &Gfx, t: &Target) -> Vec<[u8; 4]> {
        let d = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc(t.size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0), false)
        };
        unsafe {
            let mut copy = None;
            g.device.CreateTexture2D(&d, None, Some(&mut copy)).unwrap();
            let copy = copy.unwrap();
            g.ctx.CopyResource(&copy, &t.texture);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            g.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
            let mut out = Vec::new();
            for y in 0..t.size.1 as usize {
                let row = (m.pData as *const u8).add(y * m.RowPitch as usize) as *const [u8; 4];
                out.extend_from_slice(std::slice::from_raw_parts(row, t.size.0 as usize));
            }
            out
        }
    }

    /// Needs any graphics adapter; Windows always has a software one.
    #[test]
    fn composes_a_turned_monitor_with_its_cursor() {
        let g = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        // What Windows hands over for a 200x400 monitor turned 90 degrees:
        // 400x200, here blue on the left half and red on the right.
        let (blue, red) = ([200u8, 0, 0, 0], [0u8, 0, 200, 0]);
        let data: Vec<u8> = (0..400 * 200).flat_map(|i| if i % 400 < 200 { blue } else { red }).collect();
        let s = g.source((400, 200), DXGI_FORMAT_B8G8R8A8_UNORM, Some(&data)).unwrap();
        let t = g.target((200, 400)).unwrap();
        let white = g.cursor(&cursor::from_color(&[255; 10 * 10 * 4], 10, 10, 40)).unwrap();
        g.compose(&t, &s.texture, 1).unwrap();
        let clean = read(&g, &t);
        for at in [(100, 50), (-5, 395), (195, -5), (300, 50)] {
            let patch = g.stamp(&t, &white, at).unwrap();
            assert_eq!(patch.is_some(), at.0 < 200);
            assert_eq!(read(&g, &t) != clean, at.0 < 200);
            if let Some(p) = patch {
                g.restore(&t, &p);
            }
            assert!(read(&g, &t) == clean, "the cursor at {at:?} left something behind");
        }
        g.stamp(&t, &white, (100, 50)).unwrap();
        let px = read(&g, &t);
        let at = |x: usize, y: usize| px[y * 200 + x];
        assert_eq!(at(0, 0), [0; 4], "rounded corner");
        assert_eq!(at(105, 55), [255; 4], "cursor");
        assert_eq!(at(50, 100), [200, 0, 0, 255], "top is the left of the source");
        assert_eq!(at(50, 300), [0, 0, 200, 255]);
    }

    /// Takes the middle of a view that is red, green and blue from left to right.
    #[test]
    fn a_picture_is_cut_out_of_the_view_with_true_colours() {
        let g = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let stripe = |i: usize| [[128u8, 0, 0, 0], [0, 128, 0, 0], [0, 0, 128, 0]][(i % 300) / 100];
        let data: Vec<u8> = (0..300 * 100).flat_map(stripe).collect();
        let window = glam::Mat3::from_cols(glam::Vec3::new(0.5, 0.0, 0.0), glam::Vec3::new(0.0, 0.5, 0.0), glam::Vec3::new(0.25, 0.25, 1.0));
        for (format, light) in [(DXGI_FORMAT_R8G8B8A8_UNORM, false), (DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, true)] {
            let s = g.source((300, 100), format, Some(&data)).unwrap();
            let t = g.target((150, 50)).unwrap();
            g.develop(&t, &s.view, &window, light);
            let px = g.read(&t).unwrap();
            let at = |x: usize| <[u8; 4]>::try_from(&px[(25 * 150 + x) * 4..][..4]).unwrap();
            let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near(at(5), [128, 0, 0, 255]), "{:?}", at(5));
            assert!(near(at(75), [0, 128, 0, 255]), "{:?}", at(75));
            assert!(near(at(145), [0, 0, 128, 255]), "{:?}", at(145));
            assert_eq!(g.print(&t, 60).unwrap().size, (60, 20));
        }
    }

    #[test]
    fn copies_the_apps_own_drawings_unchanged() {
        let g = unsafe {
            let f: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            Gfx::new(&f.EnumAdapters1(0).unwrap()).unwrap()
        };
        let mut p = Pixmap::new(8, 8).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let t = g.target((8, 8)).unwrap();
        g.show(&t, &p).unwrap();
        assert_eq!(read(&g, &t)[27], [0, 0, 255, 255]);
        p.fill(tiny_skia::Color::from_rgba8(0, 255, 0, 255));
        g.show(&t, &p).unwrap();
        assert_eq!(read(&g, &t)[27], [0, 255, 0, 255], "a second drawing replaces the first");
    }
}
