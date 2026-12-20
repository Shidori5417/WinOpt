//! WinOpt UI uses device-independent pixels and straight RGBA colors.
pub mod controls;
mod gpu;
pub use gpu::mesh::Painter;
mod host;
pub mod motion;
mod shapes;
mod text;
pub use host::{run, run_with_theme};
use windows::{Win32::Foundation::HWND, core::Result};

pub struct Renderer {
    text: text::TextRenderer,
    gpu: gpu::Gpu,
    canvas: Canvas,
}
impl Renderer {
    pub fn new(hwnd: HWND, w: u32, h: u32, dpi: f32, force_warp: bool) -> Result<Self> {
        let gpu = gpu::Gpu::new(hwnd, w, h, force_warp, false)?;
        let text = text::TextRenderer::new(&gpu.surface()?, dpi)?;
        let canvas = Canvas::new(w as f32 * 96. / dpi, h as f32 * 96. / dpi, gpu.is_warp());
        Ok(Self { text, gpu, canvas })
    }
    /// Consume the old surface so a failed resize cannot leave a half-valid renderer.
    pub fn resize(mut self, w: u32, h: u32, dpi: f32) -> Result<Self> {
        if w == 0 || h == 0 || !dpi.is_finite() || dpi <= 0. {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        // Direct2D retains the back buffer until its render target is dropped.
        drop(self.text);
        self.gpu.resize([w, h])?;
        self.text = text::TextRenderer::new(&self.gpu.surface()?, dpi)?;
        self.canvas.width = (w as f32 * 96. / dpi).max(1.);
        self.canvas.height = (h as f32 * 96. / dpi).max(1.);
        Ok(self)
    }
    pub fn frame(&mut self, input: Input, app: &mut dyn FnMut(&mut Canvas, Input)) -> Result<()> {
        self.canvas.reset();
        app(&mut self.canvas, input);
        self.gpu.draw(self.canvas.clear, &self.canvas.vertices)?;
        self.text.draw(&self.canvas.labels)?;
        self.gpu.present()
    }
}
pub type Color = [f32; 4];

#[test]
#[ignore = "requires a Windows desktop and hardware D3D11"]
fn resize_quick_view_surfaces() {
    use windows::{Win32::UI::WindowsAndMessaging::*, core::w};
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("WinOpt resize"),
            WS_POPUP,
            0,
            0,
            400,
            240,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    for warp in [false, true] {
        let mut renderer = Renderer::new(hwnd, 320, 200, 96., warp).unwrap();
        assert_eq!(renderer.gpu.is_warp(), warp);
        for i in 0..100 {
            let width = 320 + i % 20;
            let dpi = [96., 120., 144., 192.][i as usize % 4];
            renderer = renderer.resize(width, 200, dpi).unwrap();
            renderer
                .frame(Input::default(), &mut |c, _| {
                    assert_eq!(c.width, width as f32 * 96. / dpi);
                    assert_eq!(c.height, 200. * 96. / dpi);
                    c.rect([0., 0., 100., 40.], [0., 0., 1., 1.]);
                    c.label([0., 0., 100., 40.], "Ölçüm", 14., false, [1.; 4]);
                })
                .unwrap();
        }
    }
    unsafe { DestroyWindow(hwnd) }.unwrap();
}
pub type Rect = [f32; 4];

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub press_origin: Option<[f32; 2]>,
    pub shift: bool,
    pub reduced_motion: bool,
    pub wheel: f32,
    pub pointer: Option<[f32; 2]>,
    pub click: Option<[f32; 2]>,
    pub key: Option<u32>,
    pub dark: bool,
}
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub color: Color,
}
pub struct Label {
    pub text: String,
    pub rect: Rect,
    pub size: f32,
    pub bold: bool,
    pub color: Color,
}

/// Shapes are batched in submission order. Labels form a final overlay.
pub struct Canvas {
    pub(crate) animate: bool,
    repaint_ms: Option<u32>,
    pub width: f32,
    pub height: f32,
    pub clear: Color,
    pub warp: bool,
    vertices: Vec<Vertex>,
    labels: Vec<Label>,
}
impl Canvas {
    pub fn new(width: f32, height: f32, warp: bool) -> Self {
        Self {
            animate: false,
            repaint_ms: None,
            width: width.max(1.),
            height: height.max(1.),
            warp,
            clear: [0., 0., 0., 1.],
            vertices: Vec::new(),
            labels: Vec::new(),
        }
    }
    pub fn reset(&mut self) {
        self.animate = false;
        self.repaint_ms = None;
        self.vertices.clear();
        self.labels.clear();
    }
    pub fn request_animation_frame(&mut self) {
        self.animate = true;
    }
    /// Request a data update even when Windows animations are disabled.
    pub fn request_repaint_after(&mut self, ms: u32) {
        self.repaint_ms = Some(ms.max(1).min(self.repaint_ms.unwrap_or(u32::MAX)));
    }
    pub fn delay(&self, reduced_motion: bool) -> Option<u32> {
        if self.animate && !reduced_motion {
            Some(self.repaint_ms.unwrap_or(16).min(16))
        } else {
            self.repaint_ms
        }
    }
    pub fn animation_requested(&self) -> bool {
        self.animate
    }
    pub fn triangle(&mut self, points: [[f32; 2]; 3], color: Color) {
        if points.iter().flatten().any(|x| !x.is_finite()) {
            return;
        }
        self.vertices.extend(points.map(|[x, y]| Vertex {
            pos: [x / self.width * 2. - 1., 1. - y / self.height * 2.],
            color,
        }));
    }
    pub fn rect(&mut self, [l, t, r, b]: Rect, color: Color) {
        if r <= l || b <= t {
            return;
        }
        self.triangle([[l, t], [r, t], [r, b]], color);
        self.triangle([[l, t], [r, b], [l, b]], color);
    }
    pub fn line(&mut self, [x, y]: [f32; 2], [u, v]: [f32; 2], width: f32, color: Color) {
        let len = (u - x).hypot(v - y);
        if len <= f32::EPSILON || width <= 0. {
            return;
        }
        let dx = (v - y) * width / (2. * len);
        let dy = (x - u) * width / (2. * len);
        let (a, b, c, d) = (
            [x + dx, y + dy],
            [u + dx, v + dy],
            [u - dx, v - dy],
            [x - dx, y - dy],
        );
        self.triangle([a, b, c], color);
        self.triangle([a, c, d], color);
    }
    pub fn rounded(&mut self, rect: Rect, radius: f32, color: Color) {
        self.rounded_rect(rect, radius, color);
    }
    pub fn label(
        &mut self,
        rect: Rect,
        text: impl Into<String>,
        size: f32,
        bold: bool,
        color: Color,
    ) {
        if rect[2] > rect[0] && rect[3] > rect[1] && size.is_finite() && size > 0. {
            self.labels.push(Label {
                text: text.into(),
                rect,
                size,
                bold,
                color,
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_deadlines_survive_reduced_motion_and_reset_each_frame() {
        let mut c = Canvas::new(100., 100., false);
        c.request_repaint_after(500);
        c.request_repaint_after(1000);
        c.request_animation_frame();
        assert_eq!(c.delay(false), Some(16));
        assert_eq!(c.delay(true), Some(500));
        c.reset();
        assert_eq!(c.delay(false), None);
    }
    #[test]
    fn logical_edges_map_to_clip_space() {
        let mut c = Canvas::new(960., 540., false);
        c.rect([0., 0., 960., 540.], [1.; 4]);
        assert_eq!(c.vertices.len(), 6);
        assert_eq!(c.vertices[0].pos, [-1., 1.]);
        assert_eq!(c.vertices[2].pos, [1., -1.]);
        assert_eq!(std::mem::size_of::<Vertex>(), 24);
    }
    #[test]
    fn empty_and_invalid_geometry_is_skipped() {
        let mut c = Canvas::new(0., 0., true);
        c.line([1.; 2], [1.; 2], 3., [1.; 4]);
        c.rect([0., 0., f32::NAN, 1.], [1.; 4]);
        c.rounded([3., 0., 1., 1.], 2., [1.; 4]);
        assert!(c.vertices.is_empty());
    }
    #[test]
    fn radius_clamps_and_batches_are_reusable() {
        let mut c = Canvas::new(100., 100., true);
        c.rounded([10., 10., 90., 30.], 100., [1.; 4]);
        assert!(
            c.vertices
                .iter()
                .all(|v| v.pos[0].abs() <= 0.801 && (0.399..=0.801).contains(&v.pos[1]))
        );
        assert!(!c.vertices.is_empty());
        c.label([0., 0., 50., 20.], "Ölçüm", 14., true, [1.; 4]);
        c.reset();
        assert!(c.vertices.is_empty() && c.labels.is_empty());
    }
}
