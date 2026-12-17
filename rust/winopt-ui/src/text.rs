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

/// Tied to one swap-chain surface. Recreate with the surface or monitor DPI.
pub struct TextRenderer {
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    factory: IDWriteFactory,
    formats: HashMap<(u32, bool), IDWriteTextFormat>,
    utf16: Vec<u16>,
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
                utf16: Vec::new(),
            })
        }
    }

    fn label(&mut self, label: &Label) -> Result<()> {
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
        let rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };
        let key = (label.size.to_bits(), label.bold);
        // Bound the cache even when a client animates the font size.
        if self.formats.len() >= 64 && !self.formats.contains_key(&key) {
            self.formats.clear();
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = self.formats.entry(key) {
            slot.insert(create_format(&self.factory, label.size, label.bold)?);
        }
        self.utf16.clear();
        self.utf16.extend(label.text.encode_utf16());
        // SAFETY: DrawText consumes the UTF-16 slice and rect synchronously.
        // The brush belongs to this target, which is inside a BeginDraw pair.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.target.DrawText(
                &self.utf16,
                &self.formats[&key],
                &rect,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }

    pub fn draw(&mut self, labels: &[Label]) -> Result<()> {
        if labels.is_empty() {
            return Ok(());
        }
        // SAFETY: EndDraw must run even if creating a format fails. Deferred
        // errors (including target loss) are reported by EndDraw.
        unsafe {
            self.target.BeginDraw();
            let result = labels.iter().try_for_each(|label| self.label(label));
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
