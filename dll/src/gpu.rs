//! The picture on the screen: one buffer of 16-bit pictures, one list of triangles in drawing order.

use std::mem::size_of;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR, Result, s};

pub const HOLES: u32 = 1;
pub const SHARP: u32 = 2;
pub const RED: u32 = 4;
pub const PALE: u32 = 8;
pub const MESH: u32 = 16;
pub const SOLID: u32 = 32;
pub const FADE: u32 = 64;
pub const KEYED: u32 = 128;
pub const PLANE: u32 = 256;
pub const REAL: u32 = 512;
pub const BELOW: u32 = 1024;
pub const DEEP: u32 = 2048;
/// Numbers at the start of the buffer (`shader.hlsl`).
pub const HEAD: usize = 20;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Vertex {
    pub pos: [f32; 4],
    pub uv: [f32; 2],
    pub info: [u32; 4],
}

/// What a frame is made of.
#[derive(Default)]
pub struct Frame {
    pub data: Vec<u8>,
    pub verts: Vec<Vertex>,
    /// How many times the game's 640 dots the picture is wide (0: once).
    pub wide: f32,
}

impl Frame {
    /// `head`: what the shader finds at the start of the buffer.
    pub fn start(&mut self, head: [f32; HEAD]) {
        self.data.clear();
        self.data.extend(head.into_iter().flat_map(f32::to_le_bytes));
        self.verts.clear();
    }
    pub fn picture(&mut self, pixels: &[u16]) -> u32 {
        let at = self.data.len() as u32;
        self.data.extend_from_slice(unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len() * 2) });
        at
    }
    /// One of 32 bits a dot (`DEEP`).
    pub fn deep(&mut self, pixels: &[u32]) -> u32 {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let at = self.data.len() as u32;
        self.data.extend_from_slice(unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len() * 4) });
        at
    }
    pub fn quad(&mut self, pos: [[f32; 4]; 4], uv: [[f32; 2]; 4], info: [u32; 4]) {
        let wide = if self.wide > 0.0 { self.wide } else { 1.0 };
        let pos = pos.map(|p| [p[0] / wide, p[1], p[2], p[3]]);
        for i in [0, 1, 2, 0, 2, 3] {
            self.verts.push(Vertex { pos: pos[i], uv: uv[i], info });
        }
    }
    /// A flat picture: `half` = how much of the screen it covers (1: all).
    pub fn flat(&mut self, half: [f32; 2], uv: [f32; 4], info: [u32; 4]) {
        let [x, y] = half;
        let [l, t, r, b] = uv;
        self.quad(
            [[-x, y, 0.0, 1.0], [x, y, 0.0, 1.0], [x, -y, 0.0, 1.0], [-x, -y, 0.0, 1.0]],
            [[l, t], [r, t], [r, b], [l, b]],
            info,
        );
    }
}

pub struct Gpu {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    pub hwnd: HWND,
    pub size: (u32, u32),
    /// Drawn into (several samples a pixel), and the same resolved; for this size and these samples.
    target: Option<(ID3D11Texture2D, ID3D11RenderTargetView, ID3D11Texture2D, ID3D11ShaderResourceView)>,
    target_for: ((u32, u32), u32),
    /// The CRT filter; it leaves the context set up for itself.
    pub crt: crt::Stage,
    start: std::time::Instant,
    vs: Option<ID3D11VertexShader>,
    layout: Option<ID3D11InputLayout>,
    raster: Option<ID3D11RasterizerState>,
    samplers: [Option<ID3D11SamplerState>; 3],
    draw_ps: Option<ID3D11PixelShader>,
    copy_ps: Option<ID3D11PixelShader>,
    mix: Option<ID3D11BlendState>,
    blend: Option<ID3D11BlendState>,
    vb: Option<(ID3D11Buffer, usize)>,
    /// The picture repeated over the water, with its smaller sizes, and what it was made from.
    plane: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
    plane_of: Vec<u16>,
    db: Option<(ID3D11Buffer, ID3D11ShaderResourceView, usize)>,
}

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

/// How a frame is put on the screen.
pub struct Look<'a> {
    pub window: (u32, u32),
    /// Size the picture is drawn at, over the whole window; `part`: x, y, width, height of it that is used.
    pub size: (u32, u32),
    pub part: [f32; 4],
    pub samples: u32,
    /// Through the CRT filter to this place in the window (x, y, width, height).
    pub filtered: Option<[u32; 4]>,
    /// The menu: width, height, premultiplied BGRA, and window pixels per dot.
    pub menu: Option<(u32, u32, &'a [[u8; 4]], u32)>,
    /// 256x256, 5-6-5: what the water is made of.
    pub plane: Option<&'a [u16]>,
    /// The mouse pointer: its tip, then as the menu.
    pub pointer: Option<((i32, i32), u32, u32, &'a [[u8; 4]], u32)>,
    /// The same, in the bottom-left corner.
    pub label: Option<(u32, u32, &'a [[u8; 4]], u32)>,
}

fn compile(entry: PCSTR, model: PCSTR) -> Result<ID3DBlob> {
    let src = include_str!("shader.hlsl");
    let (mut code, mut errors) = (None, None);
    unsafe {
        let r = D3DCompile(src.as_ptr().cast(), src.len(), None, None, None, entry, model, 0, 0, &mut code, Some(&mut errors));
        if let (Err(_), Some(e)) = (&r, &errors) {
            let text = std::slice::from_raw_parts(e.GetBufferPointer() as *const u8, e.GetBufferSize());
            crate::log(&format!("shader: {}", String::from_utf8_lossy(text)));
        }
        r?;
    }
    Ok(code.unwrap())
}

fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

impl Gpu {
    pub fn new(hwnd: HWND, size: (u32, u32), crt: crt::SharedCrt) -> Result<Gpu> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
            // (a picture is on the screen soon after it is made)
            dev.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: FORMAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&dev, hwnd, &desc, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES)?;

            let (vsc, psc, cpc) = (compile(s!("vs_main"), s!("vs_5_0"))?, compile(s!("ps_main"), s!("ps_5_0"))?, compile(s!("ps_copy"), s!("ps_5_0"))?);
            let (mut vs, mut ps, mut copy_ps, mut layout) = (None, None, None, None);
            dev.CreatePixelShader(bytes(&cpc), None, Some(&mut copy_ps))?;
            dev.CreateVertexShader(bytes(&vsc), None, Some(&mut vs))?;
            dev.CreatePixelShader(bytes(&psc), None, Some(&mut ps))?;
            let el = |name, format, at| D3D11_INPUT_ELEMENT_DESC { SemanticName: name, Format: format, AlignedByteOffset: at, ..Default::default() };
            dev.CreateInputLayout(
                &[el(s!("POSITION"), DXGI_FORMAT_R32G32B32A32_FLOAT, 0), el(s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 16), el(s!("INFO"), DXGI_FORMAT_R32G32B32A32_UINT, 24)],
                bytes(&vsc),
                Some(&mut layout),
            )?;
            let mut raster = None;
            dev.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), MultisampleEnable: true.into(), ..Default::default() },
                Some(&mut raster),
            )?;
            let mut blend = None;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: 15,
            };
            dev.CreateBlendState(&bd, Some(&mut blend))?;
            let mut mix = None;
            bd.RenderTarget[0].DestBlend = D3D11_BLEND_SRC1_COLOR;
            bd.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_ONE;
            dev.CreateBlendState(&bd, Some(&mut mix))?;
            let mut samplers = [None, None];
            for (s, filter) in samplers.iter_mut().zip([D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_FILTER_MIN_MAG_MIP_POINT]) {
                let to = D3D11_TEXTURE_ADDRESS_CLAMP;
                dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: filter, AddressU: to, AddressV: to, AddressW: to, ..Default::default() }, Some(s))?;
            }
            let mut wrap = None;
            let to = D3D11_TEXTURE_ADDRESS_WRAP;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_ANISOTROPIC, AddressU: to, AddressV: to, AddressW: to, MaxAnisotropy: 16, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut wrap))?;
            let [a, b] = samplers;
            let (start, crt) = (std::time::Instant::now(), crt::Stage::new(Some(crt)));
            Ok(Gpu { crt, start, vs, layout, raster, samplers: [a, b, wrap], dev, ctx, swap, hwnd, size, target: None, target_for: ((0, 0), 0), draw_ps: ps, copy_ps, mix, blend, vb: None, plane: None, plane_of: vec![], db: None })
        }
    }

    /// What all our drawing has in common.
    unsafe fn set_up(&self) {
        unsafe {
            self.ctx.VSSetShader(self.vs.as_ref(), None);
            self.ctx.PSSetSamplers(0, Some(&self.samplers));
            self.ctx.IASetInputLayout(self.layout.as_ref());
            self.ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.ctx.RSSetState(self.raster.as_ref());
        }
    }

    fn buffer(&self, len: usize, bind: D3D11_BIND_FLAG, misc: u32) -> Result<ID3D11Buffer> {
        let desc = D3D11_BUFFER_DESC { ByteWidth: len as u32, Usage: D3D11_USAGE_DYNAMIC, BindFlags: bind.0 as u32, CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32, MiscFlags: misc, StructureByteStride: 0 };
        let mut b = None;
        unsafe { self.dev.CreateBuffer(&desc, None, Some(&mut b))? };
        Ok(b.unwrap())
    }

    fn fill(&self, b: &ID3D11Buffer, from: &[u8]) -> Result<()> {
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(b, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m))?;
            std::ptr::copy_nonoverlapping(from.as_ptr(), m.pData as *mut u8, from.len());
            self.ctx.Unmap(b, 0);
        }
        Ok(())
    }

    fn texture(&self, (w, h): (u32, u32), samples: u32, bind: D3D11_BIND_FLAG, format: DXGI_FORMAT, pixels: Option<&[[u8; 4]]>) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format, SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: bind.0 as u32, ..Default::default() };
        let data = pixels.map(|p| D3D11_SUBRESOURCE_DATA { pSysMem: p.as_ptr().cast(), SysMemPitch: w * 4, SysMemSlicePitch: 0 });
        let mut t = None;
        unsafe { self.dev.CreateTexture2D(&desc, data.as_ref().map(|d| d as *const _), Some(&mut t))? };
        Ok(t.unwrap())
    }

    fn view(&self, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut v = None;
        unsafe { self.dev.CreateShaderResourceView(t, None, Some(&mut v))? };
        Ok(v.unwrap())
    }

    fn use_plane(&mut self, pixels: &[u16]) -> Result<()> {
        const N: usize = crate::plane::SIZE;
        if self.plane.is_some() && self.plane_of == pixels || pixels.len() != N * N {
            return Ok(());
        }
        let levels = N.ilog2() + 1;
        if self.plane.is_none() {
            let desc = D3D11_TEXTURE2D_DESC { Width: N as u32, Height: N as u32, MipLevels: levels, ArraySize: 1, Format: FORMAT, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            let mut t = None;
            unsafe { self.dev.CreateTexture2D(&desc, None, Some(&mut t))? };
            let t = t.unwrap();
            let v = self.view(&t)?;
            self.plane = Some((t, v));
        }
        let t = &self.plane.as_ref().unwrap().0;
        let mut level: Vec<[f32; 3]> = pixels.iter().map(|c| [(c >> 11) as f32 / 31.0, (c >> 5 & 63) as f32 / 63.0, (c & 31) as f32 / 31.0]).collect();
        let mut n = N;
        for i in 0..levels {
            let bytes: Vec<[u8; 4]> = level.iter().map(|c| [c[0], c[1], c[2], 1.0].map(|v| (v * 255.0).round() as u8)).collect();
            unsafe { self.ctx.UpdateSubresource(t, i, None, bytes.as_ptr().cast(), n as u32 * 4, 0) };
            n /= 2;
            level = (0..n * n).map(|k| {
                let (x, y, wide) = (k % n * 2, k / n * 2, n * 2);
                std::array::from_fn(|c| (level[y * wide + x][c] + level[y * wide + x + 1][c] + level[(y + 1) * wide + x][c] + level[(y + 1) * wide + x + 1][c]) / 4.0)
            }).collect();
        }
        self.plane_of = pixels.to_vec();
        Ok(())
    }

    fn vertices(&mut self, verts: &[Vertex]) -> Result<()> {
        unsafe {
            let from = std::slice::from_raw_parts(verts.as_ptr() as *const u8, size_of_val(verts));
            if self.vb.as_ref().is_none_or(|b| b.1 < from.len()) {
                let len = from.len().next_power_of_two().max(1 << 16);
                self.vb = Some((self.buffer(len, D3D11_BIND_VERTEX_BUFFER, 0)?, len));
            }
            let vb = &self.vb.as_ref().unwrap().0;
            self.fill(vb, from)?;
            let (stride, zero) = (size_of::<Vertex>() as u32, 0);
            self.ctx.IASetVertexBuffers(0, 1, Some(&Some(vb.clone())), Some(&stride), Some(&zero));
        }
        Ok(())
    }

    pub fn show(&mut self, f: &Frame, look: &Look, shot: Option<&str>) -> Result<()> {
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.set_up();
            if look.window != self.size {
                self.swap.ResizeBuffers(0, look.window.0, look.window.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                self.size = look.window;
            }
            if self.target.is_none() || self.target_for != (look.size, look.samples) {
                self.target = None;
                let samples = (0..4).map(|i| look.samples >> i).find(|n| *n <= 1 || self.dev.CheckMultisampleQualityLevels(FORMAT, *n).is_ok_and(|q| q > 0)).unwrap_or(1).max(1);
                let t = self.texture(look.size, samples, D3D11_BIND_RENDER_TARGET, FORMAT, None)?;
                let mut v = None;
                self.dev.CreateRenderTargetView(&t, None, Some(&mut v))?;
                let flat = self.texture(look.size, 1, D3D11_BIND_SHADER_RESOURCE, FORMAT, None)?;
                let seen = self.view(&flat)?;
                self.target = Some((t, v.unwrap(), flat, seen));
                self.target_for = (look.size, look.samples);
                crate::log(&format!("drawn at {}x{}, {samples} samples", look.size.0, look.size.1));
            }
            if self.db.as_ref().is_none_or(|b| b.2 < f.data.len()) {
                let len = f.data.len().next_power_of_two().max(1 << 20);
                let b = self.buffer(len, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32)?;
                let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R32_TYPELESS,
                    ViewDimension: D3D11_SRV_DIMENSION_BUFFEREX,
                    Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { BufferEx: D3D11_BUFFEREX_SRV { FirstElement: 0, NumElements: len as u32 / 4, Flags: D3D11_BUFFEREX_SRV_FLAG_RAW.0 as u32 } },
                };
                let mut v = None;
                self.dev.CreateShaderResourceView(&b, Some(&desc), Some(&mut v))?;
                self.db = Some((b, v.unwrap(), len));
            }
            if let Some(p) = look.plane {
                self.use_plane(p)?;
            }
            self.vertices(&f.verts)?;
            let (target, target_view, flat, seen) = self.target.clone().unwrap();
            let db = self.db.as_ref().unwrap();
            self.fill(&db.0, &f.data)?;
            let port = |[x, y, w, h]: [f32; 4]| [D3D11_VIEWPORT { TopLeftX: x, TopLeftY: y, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }];
            self.ctx.PSSetShaderResources(0, Some(&[Some(db.1.clone()), None, self.plane.as_ref().map(|p| p.1.clone())]));
            self.ctx.PSSetShader(self.draw_ps.as_ref(), None);
            self.ctx.ClearRenderTargetView(&target_view, &[0.0, 0.0, 0.0, 1.0]);
            self.ctx.OMSetRenderTargets(Some(&[Some(target_view)]), None);
            self.ctx.RSSetViewports(Some(&port(look.part)));
            self.ctx.OMSetBlendState(self.mix.as_ref(), None, u32::MAX);
            self.ctx.Draw(f.verts.len() as u32, 0);
            self.ctx.OMSetBlendState(self.blend.as_ref(), None, u32::MAX);
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            target.GetDesc(&mut desc);
            if desc.SampleDesc.Count > 1 {
                self.ctx.ResolveSubresource(&flat, 0, &target, 0, FORMAT);
            } else {
                self.ctx.CopyResource(&flat, &target);
            }

            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let mut back_view = None;
            self.dev.CreateRenderTargetView(&back, None, Some(&mut back_view))?;
            let mut over = Frame::default();
            let all = [0.0, 0.0, 1.0, 1.0];
            let mut pictures = vec![];
            let mut filtered = false;
            if let (Some([x, y, w, h]), Some(view)) = (look.filtered, &back_view) {
                self.ctx.ClearRenderTargetView(view, &[0.0, 0.0, 0.0, 1.0]);
                filtered = self.crt.draw(&self.dev, &self.ctx, &seen, look.size, view, &back, look.window, (x, y, w, h), 1.0, self.start.elapsed().as_secs_f64());
                self.set_up();
                self.ctx.OMSetBlendState(self.blend.as_ref(), None, u32::MAX);
            }
            for line in self.crt.take_log() {
                crate::log(&line);
            }
            if !filtered {
                let [x, y, w, h] = look.filtered.unwrap_or([0, 0, look.window.0, look.window.1]).map(|v| v as f32);
                let (ww, wh) = (look.window.0 as f32, look.window.1 as f32);
                let ([l, r], [t, b]) = ([x, x + w].map(|v| v / ww * 2.0 - 1.0), [y, y + h].map(|v| 1.0 - v / wh * 2.0));
                over.quad([[l, t, 0.0, 1.0], [r, t, 0.0, 1.0], [r, b, 0.0, 1.0], [l, b, 0.0, 1.0]], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], [0; 4]);
                pictures.push(seen);
            }
            if look.menu.is_some() {
                // (the game behind it darker)
                pictures.push(self.view(&self.texture((1, 1), 1, D3D11_BIND_SHADER_RESOURCE, FORMAT, Some(&[[0, 0, 0, 115]]))?)?);
                over.flat([1.0, 1.0], all, [1, 0, 0, 0]);
            }
            for (picture, middle) in [(look.label, false), (look.menu, true)] {
                let Some((w, h, pixels, scale)) = picture else { continue };
                pictures.push(self.view(&self.texture((w, h), 1, D3D11_BIND_SHADER_RESOURCE, DXGI_FORMAT_B8G8R8A8_UNORM, Some(pixels))?)?);
                // (on whole pixels)
                let place = |window: u32, dots: u32, corner: i32| {
                    let a = if middle { (window as i32 - (dots * scale) as i32) / 2 } else { corner };
                    [a as f32 / window as f32 * 2.0 - 1.0, (a as f32 + (dots * scale) as f32) / window as f32 * 2.0 - 1.0]
                };
                let ([l, r], [t, b]) = (place(look.window.0, w, 6 * scale as i32), place(look.window.1, h, look.window.1 as i32 - ((h + 6) * scale) as i32));
                over.quad([[l, -t, 0.0, 1.0], [r, -t, 0.0, 1.0], [r, -b, 0.0, 1.0], [l, -b, 0.0, 1.0]], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], [1, 0, 0, 0]);
            }
            if let Some(((x, y), w, h, pixels, scale)) = look.pointer {
                pictures.push(self.view(&self.texture((w, h), 1, D3D11_BIND_SHADER_RESOURCE, DXGI_FORMAT_B8G8R8A8_UNORM, Some(pixels))?)?);
                let to = |v: i32, dots: u32, window: u32| [0, dots * scale].map(|d| (v as f32 + d as f32) / window as f32 * 2.0 - 1.0);
                let ([l, r], [t, b]) = (to(x, w, look.window.0), to(y, h, look.window.1));
                over.quad([[l, -t, 0.0, 1.0], [r, -t, 0.0, 1.0], [r, -b, 0.0, 1.0], [l, -b, 0.0, 1.0]], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], [1, 0, 0, 0]);
            }
            if !over.verts.is_empty() {
                self.vertices(&over.verts)?;
            }
            self.ctx.OMSetRenderTargets(Some(&[back_view]), None);
            self.ctx.RSSetViewports(Some(&port([0.0, 0.0, look.window.0 as f32, look.window.1 as f32])));
            self.ctx.PSSetShader(self.copy_ps.as_ref(), None);
            for (i, p) in pictures.into_iter().enumerate() {
                self.ctx.PSSetShaderResources(1, Some(&[Some(p)]));
                self.ctx.Draw(6, i as u32 * 6);
            }
            self.ctx.PSSetShaderResources(1, Some(&[None]));
            if let Some(path) = shot {
                self.shot(&back, path)?;
            }
            self.swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    /// The finished picture as a BMP file (tests).
    fn shot(&self, back: &ID3D11Texture2D, path: &str) -> Result<()> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut t = None;
            self.dev.CreateTexture2D(&desc, None, Some(&mut t))?;
            let t = t.unwrap();
            self.ctx.CopyResource(&t, back);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (w, h) = (desc.Width as usize, desc.Height as usize);
            let mut out = Vec::with_capacity(54 + w * h * 4);
            out.extend_from_slice(b"BM");
            for v in [(54 + w * h * 4) as u32, 0, 54, 40, w as u32, (h as u32).wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for y in 0..h {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4);
                for p in row.chunks_exact(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], 255]);
                }
            }
            self.ctx.Unmap(&t, 0);
            let _ = std::fs::write(path, out);
        }
        Ok(())
    }
}
