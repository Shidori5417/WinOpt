//! WinOpt's indexed UI pass. Positions are logical points, colors premultiplied sRGBA.
use super::*;
use egui::{
    ColorImage, TextureId, TexturesDelta,
    epaint::{ClippedPrimitive, Primitive, Vertex as Point},
};
use std::collections::HashMap;
use windows::Win32::Foundation::RECT;

const SHADER: &str = r#"
cbuffer Projection:register(b0) { float4 transform; };
struct V { float4 position:SV_POSITION; float2 uv:TEXCOORD; float4 color:COLOR; };
V vs(float2 p:POSITION,float2 uv:TEXCOORD,float4 c:COLOR){
 V v; v.position=float4(p*transform.xy+transform.zw,0,1); v.uv=uv; v.color=c; return v;
}
Texture2D atlas:register(t0);
SamplerState linearClamp:register(s0);
float4 ps(V v):SV_TARGET { return v.color * atlas.Sample(linearClamp,v.uv); }
"#;

struct Atlas {
    image: ColorImage,
    view: Option<ID3D11ShaderResourceView>,
}
impl Atlas {
    fn patch(&mut self, [x, y]: [usize; 2], part: &ColorImage) -> Result<()> {
        let w = self.image.width();
        if x.saturating_add(part.width()) > w
            || y.saturating_add(part.height()) > self.image.height()
            || part.width() == 0
        {
            return Err(E_INVALIDARG.into());
        }
        for (row, src) in part.pixels.chunks_exact(part.width()).enumerate() {
            let start = (y + row) * w + x;
            self.image.pixels[start..start + src.len()].copy_from_slice(src);
        }
        Ok(())
    }
    fn upload(&mut self, g: &Gpu) -> Result<()> {
        let mut texture = None;
        let img = &self.image;
        let info = D3D11_TEXTURE2D_DESC {
            Width: img.width() as u32,
            Height: img.height() as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        // Color32 is four packed bytes. D3D copies this slice before returning.
        unsafe {
            g.device.CreateTexture2D(
                &info,
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: img.pixels.as_ptr().cast(),
                    SysMemPitch: info.Width * 4,
                    ..Default::default()
                }),
                Some(&mut texture),
            )?;
            g.device.CreateShaderResourceView(
                &texture.ok_or(E_FAIL)?,
                None,
                Some(&mut self.view),
            )?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Stream {
    buffer: Option<ID3D11Buffer>,
    capacity: u32,
}
impl Stream {
    fn upload<T: bytemuck::Pod>(
        &mut self,
        g: &Gpu,
        data: &[T],
        bind: D3D11_BIND_FLAG,
    ) -> Result<()> {
        let bytes: u32 = std::mem::size_of_val(data)
            .try_into()
            .map_err(|_| E_INVALIDARG)?;
        if bytes == 0 {
            return Ok(());
        }
        if self.capacity < bytes {
            let size = bytes
                .checked_next_power_of_two()
                .ok_or(E_INVALIDARG)?
                .max(4096);
            let mut buffer = None;
            unsafe {
                g.device.CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        ByteWidth: size,
                        Usage: D3D11_USAGE_DYNAMIC,
                        BindFlags: bind.0 as u32,
                        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut buffer),
                )?;
            }
            self.capacity = size;
            self.buffer = buffer;
        }
        let buf = self.buffer.as_ref().ok_or(E_FAIL)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // One discard map per stream. The allocation above covers the entire slice.
        unsafe {
            g.context
                .Map(buf, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(
                data.as_ptr().cast::<u8>(),
                mapped.pData.cast(),
                bytes as usize,
            );
            g.context.Unmap(buf, 0);
        }
        Ok(())
    }
}

struct Pass {
    gpu: Gpu,
    projection: ID3D11Buffer,
    transform: Option<[f32; 4]>,
    vertices: Stream,
    indices: Stream,
}
impl Pass {
    fn new(gpu: Gpu) -> Result<Self> {
        static VS: OnceLock<Result<Vec<u8>>> = OnceLock::new();
        static PS: OnceLock<Result<Vec<u8>>> = OnceLock::new();
        let vs = VS
            .get_or_init(|| compile(SHADER, s!("vs"), s!("vs_4_0")))
            .as_ref()
            .map_err(Clone::clone)?;
        let ps = PS
            .get_or_init(|| compile(SHADER, s!("ps"), s!("ps_4_0")))
            .as_ref()
            .map_err(Clone::clone)?;
        let d = &gpu.device;
        let c = &gpu.context;
        let mut vertex = None;
        let mut pixel = None;
        let mut layout = None;
        let mut sampler = None;
        let mut raster = None;
        let mut blend = None;
        let mut projection = None;
        let mut state = D3D11_BLEND_DESC::default();
        state.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let element = |name, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: format,
            AlignedByteOffset: offset as u32,
            ..Default::default()
        };
        unsafe {
            d.CreateVertexShader(vs, None, Some(&mut vertex))?;
            d.CreatePixelShader(ps, None, Some(&mut pixel))?;
            d.CreateInputLayout(
                &[
                    element(
                        s!("POSITION"),
                        DXGI_FORMAT_R32G32_FLOAT,
                        offset_of!(Point, pos),
                    ),
                    element(
                        s!("TEXCOORD"),
                        DXGI_FORMAT_R32G32_FLOAT,
                        offset_of!(Point, uv),
                    ),
                    element(
                        s!("COLOR"),
                        DXGI_FORMAT_R8G8B8A8_UNORM,
                        offset_of!(Point, color),
                    ),
                ],
                vs,
                Some(&mut layout),
            )?;
            d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxAnisotropy: 1,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            d.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ScissorEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
            d.CreateBlendState(&state, Some(&mut blend))?;
            c.OMSetBlendState(blend.as_ref(), None, u32::MAX);
            c.RSSetState(raster.as_ref());
            c.IASetInputLayout(layout.as_ref());
            c.VSSetShader(vertex.as_ref(), None);
            d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<[f32; 4]>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut projection),
            )?;
            c.VSSetConstantBuffers(0, Some(std::slice::from_ref(&projection)));
            c.PSSetShader(pixel.as_ref(), None);
            c.PSSetSamplers(0, Some(&[sampler]));
        }
        Ok(Self {
            gpu,
            projection: projection.ok_or(E_FAIL)?,
            transform: None,
            vertices: Stream::default(),
            indices: Stream::default(),
        })
    }
}

fn clip(rect: egui::Rect, scale: f32, [w, h]: [u32; 2]) -> Option<RECT> {
    let x = |p: f32| (p * scale).round().clamp(0., w as f32) as i32;
    let y = |p: f32| (p * scale).round().clamp(0., h as f32) as i32;
    let r = RECT {
        left: x(rect.min.x),
        top: y(rect.min.y),
        right: x(rect.max.x),
        bottom: y(rect.max.y),
    };
    (r.right > r.left && r.bottom > r.top).then_some(r)
}
struct Batch {
    rect: RECT,
    id: TextureId,
    start: u32,
    count: u32,
    base: i32,
}

/// Owned by the window thread. CPU texture mirrors survive device removal.
#[derive(Default)]
pub struct Painter {
    pass: Option<Pass>,
    size: [u32; 2],
    textures: HashMap<TextureId, Atlas>,
    points: Vec<Point>,
    indices: Vec<u32>,
    batches: Vec<Batch>,
    #[cfg(feature = "capture")]
    pub screenshot: Option<ColorImage>,
}
impl Painter {
    pub fn release(&mut self) {
        self.pass = None;
        for t in self.textures.values_mut() {
            t.view = None;
        }
    }
    fn prepare(&mut self, scale: f32, items: &[ClippedPrimitive]) -> Result<()> {
        self.points.clear();
        self.indices.clear();
        self.batches.clear();
        for item in items {
            let Some(rect) = clip(item.clip_rect, scale, self.size) else {
                continue;
            };
            let Primitive::Mesh(m) = &item.primitive else {
                return Err(E_INVALIDARG.into());
            };
            if m.indices.is_empty() {
                continue;
            }
            self.batches.push(Batch {
                rect,
                id: m.texture_id,
                start: self.indices.len() as u32,
                count: m.indices.len() as u32,
                base: self.points.len() as i32,
            });
            self.points.extend_from_slice(&m.vertices);
            self.indices.extend_from_slice(&m.indices);
        }
        Ok(())
    }
    /// # Safety
    /// hwnd must remain a valid window owned by the caller until release.
    pub unsafe fn paint(
        &mut self,
        hwnd: HWND,
        size: [u32; 2],
        scale: f32,
        items: &[ClippedPrimitive],
        delta: TexturesDelta,
        (warp, capture): (bool, bool),
    ) -> Result<()> {
        if size.contains(&0) || !scale.is_finite() || scale <= 0. {
            return Err(E_INVALIDARG.into());
        }
        if size != self.size {
            self.size = size;
            if let Some(pass) = &mut self.pass
                && pass.gpu.resize(size).is_err()
            {
                self.release()
            }
        }
        for (id, change) in delta.set {
            let egui::ImageData::Color(image) = change.image;
            if image.size.contains(&0)
                || image.width().checked_mul(image.height()) != Some(image.pixels.len())
                || image.width() > 16384
                || image.height() > 16384
            {
                return Err(E_INVALIDARG.into());
            }
            if let Some([x, y]) = change.pos {
                let t = self.textures.get_mut(&id).ok_or(E_INVALIDARG)?;
                t.patch([x, y], &image)?;
                if let (Some(p), Some(view)) = (&self.pass, &t.view) {
                    let region = D3D11_BOX {
                        left: x as u32,
                        top: y as u32,
                        front: 0,
                        right: (x + image.width()) as u32,
                        bottom: (y + image.height()) as u32,
                        back: 1,
                    };
                    unsafe {
                        p.gpu.context.UpdateSubresource(
                            &view.GetResource()?,
                            0,
                            Some(&region),
                            image.pixels.as_ptr().cast(),
                            image.width() as u32 * 4,
                            0,
                        )
                    }
                }
            } else {
                self.textures.insert(
                    id,
                    Atlas {
                        image: std::sync::Arc::unwrap_or_clone(image),
                        view: None,
                    },
                );
            }
        }
        self.prepare(scale, items)?;
        if self.render(hwnd, warp, capture, scale).is_err() {
            self.release();
            self.render(hwnd, true, capture, scale)?;
        }
        for id in delta.free {
            self.textures.remove(&id);
        }
        Ok(())
    }
    fn render(&mut self, hwnd: HWND, warp: bool, _capture: bool, scale: f32) -> Result<()> {
        let [w, h] = self.size;
        if self.pass.is_none() {
            self.pass = Some(Pass::new(Gpu::new(hwnd, w, h, warp, true)?)?)
        }
        let p = self.pass.as_mut().ok_or(E_FAIL)?;
        let g = &p.gpu;
        let transform = [2. * scale / w as f32, -2. * scale / h as f32, -1., 1.];
        if p.transform != Some(transform) {
            // The complete 16-byte buffer is copied before UpdateSubresource returns.
            unsafe {
                g.context
                    .UpdateSubresource(&p.projection, 0, None, transform.as_ptr().cast(), 0, 0)
            };
            p.transform = Some(transform);
        }
        for t in self.textures.values_mut() {
            if t.view.is_none() {
                t.upload(g)?
            }
        }
        p.vertices
            .upload(g, &self.points, D3D11_BIND_VERTEX_BUFFER)?;
        p.indices
            .upload(g, &self.indices, D3D11_BIND_INDEX_BUFFER)?;
        let c = &g.context;
        let target = g.target.as_ref().ok_or(E_FAIL)?;
        unsafe {
            c.ClearRenderTargetView(target, &[0.04, 0.04, 0.04, 1.]);
            c.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            c.IASetVertexBuffers(
                0,
                1,
                Some(&p.vertices.buffer),
                Some(&(size_of::<Point>() as u32)),
                Some(&0),
            );
            c.IASetIndexBuffer(p.indices.buffer.as_ref(), DXGI_FORMAT_R32_UINT, 0);
            let mut last = None;
            for b in &self.batches {
                if last != Some(b.id) {
                    let tex = self.textures.get(&b.id).ok_or(E_INVALIDARG)?;
                    c.PSSetShaderResources(0, Some(std::slice::from_ref(&tex.view)));
                    last = Some(b.id);
                }
                c.RSSetScissorRects(Some(&[b.rect]));
                c.DrawIndexed(b.count, b.start, b.base);
            }
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
        }
        #[cfg(feature = "capture")]
        if _capture {
            self.screenshot = Some(g.capture(self.size)?)
        }
        g.present()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, Rect, epaint::Mesh, pos2};
    #[test]
    #[ignore = "manual release timing, no GPU or presentation"]
    fn measure_prepare() {
        let mut mesh = Mesh::default();
        for i in 0..250 {
            mesh.add_colored_rect(
                Rect::from_min_size(pos2(i as f32, 12.), egui::vec2(4., 8.)),
                Color32::WHITE,
            );
        }
        let items = vec![
            ClippedPrimitive {
                clip_rect: Rect::EVERYTHING,
                primitive: Primitive::Mesh(mesh),
            };
            64
        ];
        let mut p = Painter {
            size: [1920, 1080],
            ..Default::default()
        };
        let mut samples = Vec::new();
        for i in 0..1100 {
            let start = std::time::Instant::now();
            p.prepare(1.25, std::hint::black_box(&items)).unwrap();
            std::hint::black_box(&p);
            if i >= 100 {
                samples.push(start.elapsed().as_nanos());
            }
        }
        samples.sort_unstable();
        println!(
            "64k vertices prepare ns median={} p95={}",
            samples[499], samples[949]
        );
    }

    #[cfg(feature = "capture")]
    #[test]
    #[ignore = "requires a Windows desktop and hardware D3D11"]
    fn verify_projection_pixels() {
        use windows::{Win32::UI::WindowsAndMessaging::*, core::w};
        // The test owns this hidden window and drops both swap chains before destruction.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("WinOpt test"),
                WS_POPUP,
                0,
                0,
                200,
                120,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        for warp in [false, true] {
            let mut p = Painter::default();
            let mut mesh = Mesh::default();
            mesh.add_colored_rect(
                Rect::from_min_max(pos2(8., 8.), pos2(48., 40.)),
                Color32::RED,
            );
            let items = [ClippedPrimitive {
                clip_rect: Rect::from_min_max(pos2(16., 0.), pos2(64., 64.)),
                primitive: Primitive::Mesh(mesh),
            }];
            let mut delta = TexturesDelta::default();
            delta.set.push((
                TextureId::Managed(0),
                egui::epaint::ImageDelta::full(
                    ColorImage::filled([1, 1], Color32::WHITE),
                    egui::TextureOptions::LINEAR,
                ),
            ));
            for (size, scale) in [
                ([128, 96], 1.),
                ([128, 96], 1.25),
                ([160, 112], 1.5),
                ([160, 112], 2.),
            ] {
                unsafe {
                    p.paint(
                        hwnd,
                        size,
                        scale,
                        &items,
                        std::mem::take(&mut delta),
                        (warp, true),
                    )
                }
                .unwrap();
                assert_eq!(p.pass.as_ref().unwrap().gpu.is_warp(), warp);
                let frame = p.screenshot.take().unwrap();
                for (i, pixel) in frame.pixels.iter().enumerate() {
                    let x = (i % frame.width()) as f32 / scale;
                    let y = (i / frame.width()) as f32 / scale;
                    assert_eq!(
                        *pixel == Color32::RED,
                        (16.0..48.0).contains(&x) && (8.0..40.0).contains(&y)
                    );
                }
            }
        }
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }
    #[test]
    fn dpi_clipping_rounds_shared_edges_and_skips_empty_regions() {
        let a = Rect::from_min_max(pos2(-20., 0.), pos2(11., 100.));
        let b = Rect::from_min_max(pos2(11., 0.), pos2(40., 100.));
        for dpi in [1., 1.25, 1.5, 2.] {
            let l = clip(a, dpi, [40, 35]).unwrap();
            let r = clip(b, dpi, [40, 35]).unwrap();
            assert_eq!(l.right, r.left);
            assert_eq!((l.left, r.right, r.bottom), (0, 40, 35));
            assert!(clip(Rect::NOTHING, dpi, [40, 35]).is_none());
        }
    }
    #[test]
    fn texture_patch_survives_device_loss() {
        let mut p = Painter::default();
        let id = TextureId::Managed(0);
        let mut t = Atlas {
            image: ColorImage::filled([8, 4], Color32::BLACK),
            view: None,
        };
        let glyph = ColorImage::filled([3, 2], Color32::WHITE);
        assert!(t.patch([usize::MAX, 0], &glyph).is_err());
        assert!(t.patch([6, 3], &glyph).is_err());
        t.patch([5, 2], &glyph).unwrap();
        p.textures.insert(id, t);
        p.release();
        assert_eq!(
            p.textures[&id]
                .image
                .pixels
                .iter()
                .filter(|&&c| c == Color32::WHITE)
                .count(),
            6
        );
        assert_eq!(p.textures[&id].image[(7, 3)], Color32::WHITE);
    }
    #[test]
    fn indexed_batches_keep_local_indices_and_reuse_memory() {
        let mut p = Painter {
            size: [200, 100],
            ..Default::default()
        };
        let mut m = Mesh::default();
        m.add_colored_rect(
            Rect::from_min_max(pos2(0., 0.), pos2(100., 50.)),
            Color32::WHITE,
        );
        let item = ClippedPrimitive {
            clip_rect: Rect::EVERYTHING,
            primitive: Primitive::Mesh(m),
        };
        let items = [item.clone(), item];
        p.prepare(2., &items).unwrap();
        assert_eq!(p.batches[1].base, 4);
        assert_eq!(p.batches[1].start, 6);
        assert_eq!(p.indices[..6], p.indices[6..]);
        assert_eq!(p.points[0].pos, pos2(0., 0.));
        let ptr = p.points.as_ptr();
        p.prepare(2., &items).unwrap();
        assert_eq!(p.points.as_ptr(), ptr);
    }
}
