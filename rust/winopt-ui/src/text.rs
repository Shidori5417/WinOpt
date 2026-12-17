//! Draw DirectWrite labels onto the existing opaque BGRA back buffer.
use crate::Label;
use std::collections::HashMap;
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::{Common::DXGI_FORMAT_B8G8R8A8_UNORM, IDXGISurface},
        },
    },
    core::{Result, w},
};
use windows_numerics::Vector2;

/// Tied to one swap-chain surface. Recreate with the surface or monitor DPI.
pub struct TextRenderer {
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    factory: IDWriteFactory,
    formats: HashMap<(u32, bool), IDWriteTextFormat>,
    layouts: Vec<Option<CachedLayout>>,
}

// Keep at most one layout per visible label slot. Moving or recoloring text
// does not affect its shaping. Replacing a counter discards the old value.
const MAX_SLOTS: usize = 128;
const MAX_TEXT_BYTES: usize = 512;
struct CachedLayout {
    text: String,
    size: f32,
    bold: bool,
    width: f32,
    height: f32,
    layout: IDWriteTextLayout,
}

impl CachedLayout {
    fn matches(&self, label: &Label, width: f32, height: f32) -> bool {
        self.width == width
            && self.height == height
            && self.size == label.size
            && self.bold == label.bold
            && self.text == label.text
    }
}

fn cacheable(index: usize, text: &str) -> bool {
    index < MAX_SLOTS && text.len() <= MAX_TEXT_BYTES
}

impl TextRenderer {
    /// DPI is measured in dots per inch (96 at 100%). Layout stays in DIPs.
    pub fn new(surface: &IDXGISurface, dpi: f32) -> Result<Self> {
        if !dpi.is_finite() || dpi <= 0.0 {
            return Err(E_INVALIDARG.into());
        }
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        // SAFETY: The COM wrappers own their references. D2D copies the
        // properties and brush color during creation on the render thread.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDxgiSurfaceRenderTarget(surface, &properties)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Self {
                target,
                brush,
                factory: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                formats: HashMap::new(),
                layouts: Vec::new(),
            })
        }
    }

    fn label(&mut self, index: usize, label: &Label) -> Result<()> {
        let [left, top, right, bottom] = label.rect;
        let [r, g, b, a] = label.color;
        if !label.size.is_finite()
            || label.size <= 0.0
            || !label.rect.iter().chain(&label.color).all(|v| v.is_finite())
        {
            return Err(E_INVALIDARG.into());
        }
        if label.text.is_empty() || a <= 0.0 || right <= left || bottom <= top {
            return Ok(());
        }
        let (width, height) = (right - left, bottom - top);
        if !width.is_finite() || !height.is_finite() {
            return Err(E_INVALIDARG.into());
        }
        let origin = Vector2 { X: left, Y: top };
        let color = D2D1_COLOR_F { r, g, b, a };
        if let Some(Some(cached)) = self.layouts.get(index)
            && cached.matches(label, width, height)
        {
            self.paint(origin, color, &cached.layout);
            return Ok(());
        }
        let key = (label.size.to_bits(), label.bold);
        // Bound the cache even when a client animates the font size.
        if self.formats.len() >= 64 && !self.formats.contains_key(&key) {
            self.formats.clear();
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = self.formats.entry(key) {
            slot.insert(create_format(&self.factory, label.size, label.bold)?);
        }
        // SAFETY: DirectWrite copies the supplied UTF-16 data into the layout.
        let utf16: Vec<_> = label.text.encode_utf16().collect();
        let layout = unsafe {
            self.factory
                .CreateTextLayout(&utf16, &self.formats[&key], width, height)?
        };
        self.paint(origin, color, &layout);
        if cacheable(index, &label.text) {
            self.layouts[index] = Some(CachedLayout {
                text: label.text.clone(),
                size: label.size,
                bold: label.bold,
                width,
                height,
                layout,
            });
        }
        Ok(())
    }

    fn paint(&self, origin: Vector2, color: D2D1_COLOR_F, layout: &IDWriteTextLayout) {
        // SAFETY: The target and brush belong to this device and BeginDraw is active.
        unsafe {
            self.brush.SetColor(&color);
            self.target
                .DrawTextLayout(origin, layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }

    pub fn draw(&mut self, labels: &[Label]) -> Result<()> {
        self.layouts
            .resize_with(labels.len().min(MAX_SLOTS), || None);
        if labels.is_empty() {
            return Ok(());
        }
        // SAFETY: EndDraw must run even if creating a format fails. Deferred
        // errors (including target loss) are reported by EndDraw.
        unsafe {
            self.target.BeginDraw();
            let result = labels
                .iter()
                .enumerate()
                .try_for_each(|(i, label)| self.label(i, label));
            self.target.EndDraw(None, None)?;
            result
        }
    }
}

fn create_format(factory: &IDWriteFactory, size: f32, bold: bool) -> Result<IDWriteTextFormat> {
    let weight = if bold {
        DWRITE_FONT_WEIGHT_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    // SAFETY: Both strings have static lifetime and are NUL-terminated.
    unsafe {
        let format = factory.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("tr-TR"),
        )?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        Ok(format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_cache_bounds_and_invalidation() -> Result<()> {
        assert!(cacheable(MAX_SLOTS - 1, &"ü".repeat(MAX_TEXT_BYTES / 2)));
        assert!(!cacheable(MAX_SLOTS, "x"));
        assert!(!cacheable(0, &"x".repeat(MAX_TEXT_BYTES + 1)));
        let mut label = Label {
            text: "İşlemci".into(),
            rect: [0., 0., 100., 30.],
            size: 14.,
            bold: true,
            color: [1.; 4],
        };
        let utf16: Vec<_> = label.text.encode_utf16().collect();
        // SAFETY: DirectWrite copies this live slice into the layout.
        let layout = unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            factory.CreateTextLayout(&utf16, &create_format(&factory, 14., true)?, 100., 30.)?
        };
        let cached = CachedLayout {
            text: label.text.clone(),
            size: 14.,
            bold: true,
            width: 100.,
            height: 30.,
            layout,
        };
        label.color = [0.; 4];
        label.rect = [1., 2., 101., 32.];
        assert!(cached.matches(&label, 100., 30.));
        assert!(!cached.matches(&label, 99., 30.));
        assert!(!cached.matches(&label, 100., 31.));
        label.bold = false;
        assert!(!cached.matches(&label, 100., 30.));
        label.bold = true;
        label.size = 13.;
        assert!(!cached.matches(&label, 100., 30.));
        label.size = 14.;
        label.text.push('!');
        assert!(!cached.matches(&label, 100., 30.));
        Ok(())
    }

    #[test]
    fn turkish_labels_keep_dip_size_alignment_and_weight() -> Result<()> {
        // SAFETY: The COM objects remain live through each getter, and the
        // locale buffer includes room for the trailing NUL.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            for (bold, weight) in [
                (true, DWRITE_FONT_WEIGHT_BOLD),
                (false, DWRITE_FONT_WEIGHT_NORMAL),
            ] {
                let format = create_format(&factory, 14.5, bold)?;
                assert_eq!(format.GetFontSize(), 14.5);
                assert_eq!(format.GetFontWeight(), weight);
                assert_eq!(format.GetTextAlignment(), DWRITE_TEXT_ALIGNMENT_LEADING);
                assert_eq!(
                    format.GetParagraphAlignment(),
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                );
                assert_eq!(format.GetWordWrapping(), DWRITE_WORD_WRAPPING_NO_WRAP);
                let mut locale = [0; 6];
                format.GetLocaleName(&mut locale)?;
                assert!(String::from_utf16_lossy(&locale).eq_ignore_ascii_case("tr-TR\0"));
            }
        }
        Ok(())
    }
}
