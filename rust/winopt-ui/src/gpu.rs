//! D3D11 triangle batch on a BGRA surface shared with the text pass.
pub mod mesh;
use crate::Vertex;
use std::{mem::offset_of, sync::OnceLock};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, HWND},
        Graphics::{
            Direct3D::{Fxc::D3DCompile, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{PCSTR, Result, s},
};

const SOURCE: &str = r#"
struct Varying { float4 position : SV_POSITION; float4 color : COLOR; };
Varying vs(float2 position : POSITION, float4 color : COLOR) {
    Varying v;
    v.position = float4(position, 0, 1);
    v.color = color;
    return v;
}
float4 ps(Varying v) : SV_TARGET { return v.color; }
"#;

fn compile(source: &str, entry: PCSTR, profile: PCSTR) -> Result<Vec<u8>> {
    let mut blob = None;
    // SAFETY: the only callers pass string literals. Copy the returned blob
    // while its COM reference is still live.
    unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            profile,
            0,
            0,
            &mut blob,
            None,
        )?;
        let blob = blob.ok_or(E_FAIL)?;
        Ok(
            std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize())
                .to_vec(),
        )
    }
}

pub struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    target: Option<ID3D11RenderTargetView>,
    chain: IDXGISwapChain,
    buffer: Option<ID3D11Buffer>,
    capacity: u32,
    warp: bool,
}

impl Gpu {
    pub fn new(
        hwnd: HWND,
        width: u32,
        height: u32,
        force_warp: bool,
        indexed: bool,
    ) -> Result<Self> {
        if hwnd.0.is_null() || width == 0 || height == 0 {
            return Err(E_INVALIDARG.into());
        }
        if !force_warp && let Ok(gpu) = Self::create(hwnd, width, height, false, indexed) {
            return Ok(gpu);
        }
        Self::create(hwnd, width, height, true, indexed)
    }

    fn create(hwnd: HWND, width: u32, height: u32, warp: bool, indexed: bool) -> Result<Self> {
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: hwnd,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            Flags: 0,
        };
        let mut device = None;
        let mut chain = None;
        let mut context = None;
        // SAFETY: descriptors and bytecode live through creation. The immediate
        // context holds the pipeline state references until it is released.
        unsafe {
            D3D11CreateDeviceAndSwapChain(
                None,
                if warp {
                    D3D_DRIVER_TYPE_WARP
                } else {
                    D3D_DRIVER_TYPE_HARDWARE
                },
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[
                    D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_10_1,
                    D3D_FEATURE_LEVEL_10_0,
                ]),
                D3D11_SDK_VERSION,
                Some(&desc),
                Some(&mut chain),
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.ok_or(E_FAIL)?;
            let chain = chain.ok_or(E_FAIL)?;
            let context = context.ok_or(E_FAIL)?;
            let factory: IDXGIFactory = chain.GetParent()?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let texture: ID3D11Texture2D = chain.GetBuffer(0)?;
            let mut target = None;
            device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            if !indexed {
                // Keep shader bytecode across device resets and window resizes.
                static VS: OnceLock<Result<Vec<u8>>> = OnceLock::new();
                static PS: OnceLock<Result<Vec<u8>>> = OnceLock::new();
                let vs = VS
                    .get_or_init(|| compile(SOURCE, s!("vs"), s!("vs_4_0")))
                    .as_ref()
                    .map_err(Clone::clone)?;
                let ps = PS
                    .get_or_init(|| compile(SOURCE, s!("ps"), s!("ps_4_0")))
                    .as_ref()
                    .map_err(Clone::clone)?;
                let mut vertex = None;
                let mut pixel = None;
                let mut layout = None;
                device.CreateVertexShader(vs, None, Some(&mut vertex))?;
                device.CreatePixelShader(ps, None, Some(&mut pixel))?;
                device.CreateInputLayout(
                    &[
                        D3D11_INPUT_ELEMENT_DESC {
                            SemanticName: s!("POSITION"),
                            Format: DXGI_FORMAT_R32G32_FLOAT,
                            AlignedByteOffset: offset_of!(Vertex, pos) as u32,
                            ..Default::default()
                        },
                        D3D11_INPUT_ELEMENT_DESC {
                            SemanticName: s!("COLOR"),
                            Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                            AlignedByteOffset: offset_of!(Vertex, color) as u32,
                            ..Default::default()
                        },
                    ],
                    vs,
                    Some(&mut layout),
                )?;
                let mut blend = None;
                let mut state = D3D11_BLEND_DESC::default();
                state.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                    BlendEnable: true.into(),
                    SrcBlend: D3D11_BLEND_SRC_ALPHA,
                    DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOp: D3D11_BLEND_OP_ADD,
                    SrcBlendAlpha: D3D11_BLEND_ONE,
                    DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                    BlendOpAlpha: D3D11_BLEND_OP_ADD,
                    RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                };
                device.CreateBlendState(&state, Some(&mut blend))?;
                let mut raster = None;
                device.CreateRasterizerState(
                    &D3D11_RASTERIZER_DESC {
                        FillMode: D3D11_FILL_SOLID,
                        CullMode: D3D11_CULL_NONE,
                        DepthClipEnable: true.into(),
                        ..Default::default()
                    },
                    Some(&mut raster),
                )?;
                context.RSSetState(raster.as_ref());
                context.OMSetBlendState(blend.as_ref(), None, u32::MAX);
                context.IASetInputLayout(layout.as_ref());

                context.VSSetShader(vertex.as_ref(), None);
                context.PSSetShader(pixel.as_ref(), None);
            }
            Ok(Self {
                device,
                context,
                target,
                chain,
                buffer: None,
                capacity: 0,
                warp,
            })
        }
    }

    pub fn surface(&self) -> Result<IDXGISurface> {
        unsafe { self.chain.GetBuffer(0) }
    }

    pub fn draw(&mut self, clear: [f32; 4], vertices: &[Vertex]) -> Result<()> {
        let bytes = u32::try_from(size_of_val(vertices)).map_err(|_| E_INVALIDARG)?;
        // SAFETY: reserve at least the exact byte count before mapping. The
        // only operation inside the Map/Unmap pair is a non-overlapping copy.
        unsafe {
            if bytes > self.capacity {
                let capacity = bytes
                    .checked_next_power_of_two()
                    .ok_or(E_INVALIDARG)?
                    .max(4096);
                let mut buffer = None;
                self.device.CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        ByteWidth: capacity,
                        Usage: D3D11_USAGE_DYNAMIC,
                        BindFlags: D3D11_BIND_VERTEX_BUFFER.0 as u32,
                        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut buffer),
                )?;
                self.buffer = Some(buffer.ok_or(E_FAIL)?);
                self.capacity = capacity;
            }
            let ctx = &self.context;
            ctx.ClearRenderTargetView(self.target.as_ref().ok_or(E_FAIL)?, &clear);
            if bytes > 0 {
                let buffer = self.buffer.as_ref().ok_or(E_FAIL)?;
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
                std::ptr::copy_nonoverlapping(
                    vertices.as_ptr(),
                    mapped.pData.cast(),
                    vertices.len(),
                );
                ctx.Unmap(buffer, 0);
                ctx.IASetVertexBuffers(
                    0,
                    1,
                    Some(&self.buffer),
                    Some(&(size_of::<Vertex>() as u32)),
                    Some(&0),
                );
                ctx.OMSetRenderTargets(Some(std::slice::from_ref(&self.target)), None);
                ctx.Draw(vertices.len() as u32, 0);
                ctx.OMSetRenderTargets(None, None);
            }
            // Submit before the independent Direct2D text pass uses the surface.
            ctx.Flush();
        }
        Ok(())
    }
    pub fn present(&self) -> Result<()> {
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() }
    }
    pub fn is_warp(&self) -> bool {
        self.warp
    }
}

impl Gpu {
    pub(crate) fn resize(&mut self, [w, h]: [u32; 2]) -> Result<()> {
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            self.target = None;
            self.chain
                .ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            self.device
                .CreateRenderTargetView(&back, None, Some(&mut self.target))?;
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.,
                ..Default::default()
            }]));
        }
        Ok(())
    }
    #[cfg(feature = "capture")]
    fn capture(&self, [w, h]: [u32; 2]) -> Result<egui::ColorImage> {
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        unsafe {
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut desc);
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))?;
            let stage = staging.ok_or(E_FAIL)?;
            self.context.CopyResource(&stage, &back);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for (row, line) in pixels.chunks_exact_mut(w as usize * 4).enumerate() {
                std::ptr::copy_nonoverlapping(
                    map.pData.cast::<u8>().add(row * map.RowPitch as usize),
                    line.as_mut_ptr(),
                    line.len(),
                );
            }
            self.context.Unmap(&stage, 0);
        }
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2)
        }
        Ok(egui::ColorImage::from_rgba_premultiplied(
            [w as usize, h as usize],
            &pixels,
        ))
    }
}
