use eframe::egui::*;
pub const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub sub: Color32,
    pub border: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub warn: Color32,
    pub purple: Color32,
}
impl Palette {
    pub fn get(light: bool) -> Self {
        if light {
            Self {
                bg: rgb(0xf2f5fa),
                panel: Color32::WHITE,
                sub: rgb(0xe6edf7),
                border: rgb(0xd8e1ee),
                fg: rgb(0x152139),
                muted: rgb(0x50647d),
                accent: rgb(0x145bc8),
                green: rgb(0x08785d),
                warn: rgb(0x9c5509),
                purple: rgb(0x7147c8),
            }
        } else {
            Self {
                bg: rgb(0x0c1018),
                panel: rgb(0x141b27),
                sub: rgb(0x1d2839),
                border: rgb(0x253144),
                fg: rgb(0xeaf0fb),
                muted: rgb(0x9faec6),
                accent: rgb(0x78b5ff),
                green: rgb(0x56dcb4),
                warn: rgb(0xffba73),
                purple: rgb(0xb5a0ff),
            }
        }
    }
    pub fn card(self) -> Frame {
        Frame::new()
            .fill(self.panel)
            .inner_margin(12)
            .stroke(Stroke::new(1_f32, self.border))
            .corner_radius(10)
    }
    pub fn button(self, ui: &mut Ui, label: &str, primary: bool) -> Response {
        let (fill, ink) = if primary {
            (rgb(0x2565d6), Color32::WHITE)
        } else {
            (self.sub, self.fg)
        };
        ui.add(
            Button::new(RichText::new(label).color(ink).size(14.))
                .corner_radius(8)
                .fill(fill)
                .min_size(vec2(0., 34.)),
        )
    }
    pub fn apply(self, ctx: &Context, light: bool) {
        let mut v = if light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.panel_fill = self.bg;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.sub;
        v.override_text_color = Some(self.fg);
        v.widgets.noninteractive.bg_stroke.color = self.border;
        v.selection.bg_fill = if light { rgb(0xc8dcff) } else { rgb(0x2258b5) };
        v.selection.stroke.color = self.fg;
        v.widgets.inactive.bg_fill = self.sub;
        v.widgets.inactive.weak_bg_fill = self.sub;
        v.widgets.hovered.bg_stroke = Stroke::new(1_f32, self.accent);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.active,
            &mut v.widgets.hovered,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = CornerRadius::same(8);
        }
        v.hyperlink_color = self.accent;
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(8., 6.);
            s.spacing.button_padding = vec2(11., 6.);
            s.spacing.interact_size.y = 32.;
            s.spacing.icon_width = 17.;
            s.spacing.scroll = style::ScrollStyle::floating();
            s.animation_time = 0.12;
            for (k, n) in [
                (TextStyle::Body, 15.),
                (TextStyle::Button, 14.),
                (TextStyle::Heading, 25.),
                (TextStyle::Small, 13.),
            ] {
                s.text_styles.insert(k, FontId::proportional(n));
            }
        });
    }
}
pub fn fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("Fonts");
    for (name, file, family) in [
        ("ui", "segoeui.ttf", FontFamily::Proportional),
        ("bold", "seguisb.ttf", FontFamily::Name("bold".into())),
        ("icons", "segmdl2.ttf", FontFamily::Name("icons".into())),
    ] {
        let mut fallback = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(bytes) = if name == "icons" {
            std::fs::read(dir.join("SegoeFluentIcons.ttf"))
                .or_else(|_| std::fs::read(dir.join(file)))
        } else {
            std::fs::read(dir.join(file))
        } {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(bytes).into());
            fallback.insert(0, name.into());
        }
        fonts.families.insert(family, fallback);
    }
    ctx.set_fonts(fonts);
}
pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("bold".into())))
}
pub fn icon(code: char, size: f32) -> FontId {
    let _ = code;
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn symbol(code: char, size: f32) -> RichText {
    RichText::new(code.to_string()).font(icon(code, size))
}
pub fn nav(ui: &mut Ui, p: Palette, code: char, text: &str, selected: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    let c = if selected {
        p.accent
    } else if r.hovered() {
        p.fg
    } else {
        p.muted
    };
    if r.hovered() || selected {
        ui.painter().rect_filled(
            rect,
            8,
            if selected {
                p.accent.gamma_multiply(0.15)
            } else {
                p.sub
            },
        );
    }
    if r.has_focus() {
        ui.painter()
            .rect_stroke(rect, 8, Stroke::new(1_f32, p.accent), StrokeKind::Inside);
    }
    if selected {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.left_center() + vec2(0., -9.), vec2(3., 18.)),
            2,
            p.accent,
        );
    }
    ui.painter().text(
        rect.left_center() + vec2(21., 0.),
        Align2::CENTER_CENTER,
        code,
        icon(code, 16.),
        c,
    );
    ui.painter().text(
        rect.left_center() + vec2(43., -1.),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.5),
        c,
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
}
#[test]
fn text_contrast_on_dashboard_surfaces() {
    fn luminance(c: Color32) -> f64 {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| {
            let x = f64::from(v) / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    }
    for light in [true, false] {
        let p = Palette::get(light);
        for surface in [p.bg, p.panel, p.sub] {
            for color in [p.fg, p.muted, p.accent, p.green, p.purple, p.warn] {
                let a = luminance(surface);
                let b = luminance(color);
                assert!(a.max(b) / a.min(b) >= 4.5, "{surface:?} and {color:?}");
            }
        }
    }
    assert!(luminance(Color32::WHITE) / luminance(rgb(0x2565d6)) >= 4.5);
}
