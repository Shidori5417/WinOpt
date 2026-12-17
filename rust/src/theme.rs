use eframe::egui::*;

const PRIMARY_COBALT_IDLE: Color32 = rgb(0x1f5cd6);
const PRIMARY_COBALT_HOVER: Color32 = rgb(0x2b6ae3);
const PRIMARY_COBALT_PRESS: Color32 = rgb(0x1748ad);
const PRIMARY_COBALT_BORDER: Color32 = rgb(0x3672e8);
const PRIMARY_COBALT_BORDER_HOVER: Color32 = rgb(0x7cb0ff);

const CONTROL_RADIUS: f32 = 6.0;
const CARD_RADIUS: u8 = 8;

/// Converts a 24-bit `0xRRGGBB` literal into an opaque [`Color32`].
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

#[derive(Clone, Copy)]
struct MotionState {
    hover: f32,
    press: f32,
    focus: f32,
    select: f32,
}

/// Queries the Windows client-area animation preference (`SPI_GETCLIENTAREAANIMATION`).
fn os_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut enabled).cast(),
            0,
        )
    };
    ok == 0 || enabled != 0
}

/// Returns whether UI motion should animate, caching the OS preference briefly per context.
fn animations_enabled(ctx: &Context) -> bool {
    #[derive(Clone, Copy)]
    struct CachedAnimPref {
        checked_at: f64,
        enabled: bool,
    }

    let now = ctx.input(|i| i.time);
    let key = Id::new("winopt_os_anim");
    if let Some(cached) = ctx.data(|d| d.get_temp::<CachedAnimPref>(key))
        && (now - cached.checked_at).abs() < 0.5
    {
        return cached.enabled;
    }
    let enabled = os_animations_enabled();
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            CachedAnimPref {
                checked_at: now,
                enabled,
            },
        );
    });
    enabled
}

/// Samples smoothed interaction weights and snaps immediately when animations are disabled.
fn sample_motion(
    ctx: &Context,
    id: Id,
    enabled: bool,
    hovered: bool,
    pressed: bool,
    focused: bool,
    selected: bool,
) -> MotionState {
    let h = enabled && hovered;
    let p = enabled && pressed;
    let f = enabled && focused;
    let allow_motion = animations_enabled(ctx) && ctx.style().animation_time > 0.0;
    if !allow_motion {
        return MotionState {
            hover: if h { 1.0 } else { 0.0 },
            press: if p { 1.0 } else { 0.0 },
            focus: if f { 1.0 } else { 0.0 },
            select: if selected { 1.0 } else { 0.0 },
        };
    }
    MotionState {
        hover: ctx
            .animate_bool_with_time_and_easing(id.with("h"), h, 0.13, emath::easing::cubic_out)
            .clamp(0.0, 1.0),
        press: ctx
            .animate_bool_with_time_and_easing(id.with("p"), p, 0.08, emath::easing::cubic_out)
            .clamp(0.0, 1.0),
        focus: ctx
            .animate_bool_with_time_and_easing(id.with("f"), f, 0.13, emath::easing::cubic_out)
            .clamp(0.0, 1.0),
        select: ctx
            .animate_bool_with_time_and_easing(
                id.with("s"),
                selected,
                0.15,
                emath::easing::cubic_out,
            )
            .clamp(0.0, 1.0),
    }
}

/// Tracks the last pointer position over a control so hover-out fades smoothly from the exit point.
fn pointer_pos_for_transition(
    ctx: &Context,
    id: Id,
    rect: Rect,
    response: &Response,
    hover_t: f32,
) -> Option<Pos2> {
    let key = id.with("ptr");
    if let Some(pos) = response.hover_pos() {
        let size = rect.size().max(Vec2::splat(1.0));
        let norm = vec2(
            ((pos.x - rect.left()) / size.x).clamp(0.0, 1.0),
            ((pos.y - rect.top()) / size.y).clamp(0.0, 1.0),
        );
        ctx.data_mut(|d| d.insert_temp(key, norm));
        return Some(pos);
    }
    if hover_t <= 0.001 {
        return None;
    }
    ctx.data(|d| d.get_temp::<Vec2>(key)).map(|norm| {
        pos2(
            rect.left() + norm.x * rect.width(),
            rect.top() + norm.y * rect.height(),
        )
    })
}

/// Paints a pointer-tracking interior sheen and hairline catch clipped inside the flat span.
fn paint_pointer_sheen(
    painter: &Painter,
    rect: Rect,
    pos: Option<Pos2>,
    radius: f32,
    surface_tint: Color32,
    edge_tint: Color32,
    strength: f32,
) {
    let Some(pos) = pos else {
        return;
    };
    let strength = strength.clamp(0.0, 1.0);
    if strength <= 0.01 {
        return;
    }
    let x_min = rect.left() + radius;
    let x_max = rect.right() - radius;
    if x_max - x_min < 8.0 || rect.height() < 8.0 {
        return;
    }
    let center = pos.x.clamp(x_min, x_max);
    let half_span = ((x_max - x_min) * 0.45).clamp(16.0, 56.0);
    let left = (center - half_span).max(x_min);
    let right = (center + half_span).min(x_max);
    if right - left < 4.0 {
        return;
    }
    let left_fade = (1.0 - (center - left) / half_span).clamp(0.0, 1.0);
    let right_fade = (1.0 - (right - center) / half_span).clamp(0.0, 1.0);
    let top_y = rect.top() + 1.0;
    let bot_y = rect.bottom() - 1.0;

    let mut mesh = epaint::Mesh::default();
    let add_strip = |mesh: &mut epaint::Mesh, y0: f32, y1: f32, peak: Color32| {
        if peak.a() == 0 {
            return;
        }
        let base = mesh.vertices.len() as u32;
        let c_left = peak.gamma_multiply(left_fade);
        let c_right = peak.gamma_multiply(right_fade);
        let uv = epaint::WHITE_UV;
        mesh.vertices.extend_from_slice(&[
            epaint::Vertex {
                pos: pos2(left, y0),
                uv,
                color: c_left,
            },
            epaint::Vertex {
                pos: pos2(left, y1),
                uv,
                color: c_left,
            },
            epaint::Vertex {
                pos: pos2(center, y0),
                uv,
                color: peak,
            },
            epaint::Vertex {
                pos: pos2(center, y1),
                uv,
                color: peak,
            },
            epaint::Vertex {
                pos: pos2(right, y0),
                uv,
                color: c_right,
            },
            epaint::Vertex {
                pos: pos2(right, y1),
                uv,
                color: c_right,
            },
        ]);
        mesh.indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base + 1,
            base + 3,
            base + 2,
            base + 2,
            base + 3,
            base + 4,
            base + 3,
            base + 5,
            base + 4,
        ]);
    };

    add_strip(
        &mut mesh,
        top_y,
        bot_y,
        surface_tint.gamma_multiply(strength),
    );
    add_strip(
        &mut mesh,
        top_y,
        top_y + 1.0,
        edge_tint.gamma_multiply(strength),
    );
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }
}

/// Paints an animated keyboard focus ring inside the widget bounds to avoid scroll clipping.
fn paint_focus_ring(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    accent: Color32,
    inner_contrast: Option<Color32>,
    focus_t: f32,
) {
    let focus_t = focus_t.clamp(0.0, 1.0);
    if focus_t <= 0.01 {
        return;
    }
    let width = 1.0 + 0.5 * focus_t;
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(width, accent.gamma_multiply(focus_t)),
        StrokeKind::Inside,
    );
    if let Some(contrast) = inner_contrast {
        painter.rect_stroke(
            rect.shrink(1.5),
            (radius - 1.5).max(1.0),
            Stroke::new(1.0_f32, contrast.gamma_multiply(0.85 * focus_t)),
            StrokeKind::Inside,
        );
    }
}

impl Palette {
    pub fn get(light: bool) -> Self {
        if light {
            Self {
                bg: Color32::WHITE,
                panel: rgb(0xf7f7f8),
                sub: rgb(0xededef),
                border: rgb(0xe0e0e4),
                fg: rgb(0x111113),
                muted: rgb(0x56565c),
                accent: rgb(0x1a56c8),
                green: rgb(0x0d7453),
                warn: rgb(0x9a4f06),
                purple: rgb(0x6941c6),
            }
        } else {
            Self {
                bg: rgb(0x080808),
                panel: rgb(0x111111),
                sub: rgb(0x1a1a1a),
                border: rgb(0x262626),
                fg: rgb(0xf4f4f5),
                muted: rgb(0x9e9ea4),
                accent: rgb(0x63a2ff),
                green: rgb(0x43d997),
                warn: rgb(0xf7b046),
                purple: rgb(0xb59eff),
            }
        }
    }

    pub fn card(self) -> Frame {
        Frame::new()
            .fill(self.panel)
            .inner_margin(12)
            .stroke(Stroke::new(1_f32, self.border))
            .corner_radius(CARD_RADIUS)
    }

    pub fn button(self, ui: &mut Ui, label: &str, primary: bool) -> Response {
        let enabled = ui.is_enabled();
        let font = if primary {
            FontId::new(14., FontFamily::Name("bold".into()))
        } else {
            FontId::proportional(14.)
        };
        let base_ink = if primary { Color32::WHITE } else { self.fg };
        let ink = if enabled {
            base_ink
        } else {
            ui.visuals().disable(base_ink)
        };
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
        let desired = vec2(galley.size().x + 28., (galley.size().y + 12.).max(34.));
        let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));

        if ui.is_rect_visible(rect) {
            let ctx = ui.ctx().clone();
            let motion = sample_motion(
                &ctx,
                response.id,
                enabled,
                response.hovered(),
                response.is_pointer_button_down_on(),
                response.has_focus(),
                false,
            );
            let (idle_fill, hover_fill, press_fill, idle_stroke, hover_stroke) = if primary {
                (
                    PRIMARY_COBALT_IDLE,
                    PRIMARY_COBALT_HOVER,
                    PRIMARY_COBALT_PRESS,
                    PRIMARY_COBALT_BORDER,
                    PRIMARY_COBALT_BORDER_HOVER,
                )
            } else {
                (
                    self.sub,
                    self.sub.lerp_to_gamma(self.border, 0.55),
                    self.border,
                    self.border,
                    self.accent,
                )
            };

            let mut fill = idle_fill
                .lerp_to_gamma(hover_fill, motion.hover)
                .lerp_to_gamma(press_fill, motion.press);
            let mut stroke_color =
                idle_stroke.lerp_to_gamma(hover_stroke, motion.hover.max(motion.press));
            if !enabled {
                fill = ui.visuals().disable(idle_fill);
                stroke_color = ui.visuals().disable(idle_stroke);
            }

            let painter = ui.painter();
            painter.rect_filled(rect, CONTROL_RADIUS, fill);

            if enabled {
                let ptr =
                    pointer_pos_for_transition(&ctx, response.id, rect, &response, motion.hover);
                let (surface_tint, edge_tint) = if primary {
                    (
                        Color32::WHITE.gamma_multiply(0.08),
                        Color32::WHITE.gamma_multiply(0.32),
                    )
                } else {
                    (
                        self.accent.gamma_multiply(0.06),
                        self.accent.gamma_multiply(0.36),
                    )
                };
                paint_pointer_sheen(
                    painter,
                    rect,
                    ptr,
                    CONTROL_RADIUS,
                    surface_tint,
                    edge_tint,
                    motion.hover * (1.0 - 0.55 * motion.press),
                );
            }

            painter.rect_stroke(
                rect,
                CONTROL_RADIUS,
                Stroke::new(1_f32, stroke_color),
                StrokeKind::Inside,
            );
            paint_focus_ring(
                painter,
                rect,
                CONTROL_RADIUS,
                self.accent,
                primary.then_some(Color32::WHITE),
                motion.focus,
            );

            let text_center = rect.center() + vec2(0., 0.75 * motion.press);
            let text_pos = Align2::CENTER_CENTER
                .anchor_size(text_center, galley.size())
                .min;
            painter.galley(text_pos, galley, ink);
        }

        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }

    pub fn apply(self, ctx: &Context, light: bool) {
        let anim = animations_enabled(ctx);
        let mut v = if light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.dark_mode = !light;
        v.panel_fill = self.bg;
        v.window_fill = self.panel;
        v.window_stroke = Stroke::new(1_f32, self.border);
        v.window_corner_radius = CornerRadius::same(CARD_RADIUS);
        v.menu_corner_radius = CornerRadius::same(CARD_RADIUS);
        v.window_shadow = Shadow {
            offset: [0, 8],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(if light { 24 } else { 140 }),
        };
        v.popup_shadow = Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(if light { 18 } else { 110 }),
        };
        v.extreme_bg_color = self.sub;
        v.text_edit_bg_color = Some(if light { Color32::WHITE } else { rgb(0x0c0c0c) });
        v.faint_bg_color = if light { rgb(0xf2f2f4) } else { rgb(0x141414) };
        v.code_bg_color = self.sub;
        v.override_text_color = Some(self.fg);
        v.weak_text_color = Some(self.muted);
        v.warn_fg_color = self.warn;
        v.error_fg_color = if light { rgb(0xc92a2a) } else { rgb(0xff6b6b) };
        v.hyperlink_color = self.accent;
        v.text_cursor.stroke = Stroke::new(1.5_f32, self.accent);
        v.selection.bg_fill = if light { rgb(0xdbe8ff) } else { rgb(0x1a3668) };
        v.selection.stroke = Stroke::new(1_f32, self.accent);
        v.slider_trailing_fill = true;
        v.handle_shape = style::HandleShape::Circle;

        let hover_fill = if light { rgb(0xe4e4e7) } else { rgb(0x222225) };
        let active_fill = if light { rgb(0xdadadf) } else { rgb(0x2a2a2e) };
        let radius = CornerRadius::same(CONTROL_RADIUS as u8);

        v.widgets.noninteractive.bg_fill = self.panel;
        v.widgets.noninteractive.weak_bg_fill = self.panel;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, self.border);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, self.muted);

        v.widgets.inactive.bg_fill = self.sub;
        v.widgets.inactive.weak_bg_fill = self.sub;
        v.widgets.inactive.bg_stroke = Stroke::new(1_f32, self.border);
        v.widgets.inactive.fg_stroke = Stroke::new(1_f32, self.fg);

        v.widgets.hovered.bg_fill = hover_fill;
        v.widgets.hovered.weak_bg_fill = hover_fill;
        v.widgets.hovered.bg_stroke = Stroke::new(1_f32, self.accent);
        v.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, self.fg);

        v.widgets.active.bg_fill = active_fill;
        v.widgets.active.weak_bg_fill = active_fill;
        v.widgets.active.bg_stroke = Stroke::new(1.5_f32, self.accent);
        v.widgets.active.fg_stroke = Stroke::new(1.5_f32, self.fg);

        v.widgets.open.bg_fill = self.sub;
        v.widgets.open.weak_bg_fill = self.sub;
        v.widgets.open.bg_stroke = Stroke::new(1_f32, self.accent);
        v.widgets.open.fg_stroke = Stroke::new(1_f32, self.fg);

        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.active,
            &mut v.widgets.hovered,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = radius;
            w.expansion = 0.0;
        }

        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(8., 6.);
            s.spacing.button_padding = vec2(12., 6.);
            s.spacing.menu_margin = Margin::same(6);
            s.spacing.interact_size.y = 32.;
            s.spacing.icon_width = 16.;
            s.spacing.icon_width_inner = 9.;
            s.spacing.icon_spacing = 6.;
            s.spacing.slider_rail_height = 6.;
            s.spacing.scroll = style::ScrollStyle {
                floating: true,
                bar_width: 8.0,
                handle_min_length: 20.0,
                bar_inner_margin: 2.0,
                bar_outer_margin: 2.0,
                floating_width: 3.0,
                floating_allocated_width: 4.0,
                foreground_color: true,
                dormant_background_opacity: 0.0,
                active_background_opacity: 0.25,
                interact_background_opacity: 0.45,
                dormant_handle_opacity: 0.22,
                active_handle_opacity: 0.55,
                interact_handle_opacity: 0.90,
            };
            s.animation_time = if anim { 0.14 } else { 0.0 };
            s.always_scroll_the_only_direction = true;
            s.scroll_animation = if anim {
                style::ScrollAnimation::new(1400.0, Rangef::new(0.08, 0.22))
            } else {
                style::ScrollAnimation::none()
            };
            for (k, font) in [
                (TextStyle::Body, FontId::proportional(14.5)),
                (TextStyle::Button, FontId::proportional(14.)),
                (
                    TextStyle::Heading,
                    FontId::new(24., FontFamily::Name("bold".into())),
                ),
                (TextStyle::Small, FontId::proportional(13.)),
                (TextStyle::Monospace, FontId::monospace(13.5)),
            ] {
                s.text_styles.insert(k, font);
            }
        });
    }
}

pub fn fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("Fonts");
    let load = |candidates: &[&str]| {
        candidates
            .iter()
            .find_map(|file| std::fs::read(dir.join(file)).ok())
    };
    for (name, candidates, family) in [
        ("ui", &["segoeui.ttf"][..], FontFamily::Proportional),
        (
            "bold",
            &["seguisb.ttf", "segoeuib.ttf"][..],
            FontFamily::Name("bold".into()),
        ),
        (
            "icons",
            &["SegoeFluentIcons.ttf", "SegoeIcons.ttf", "segmdl2.ttf"][..],
            FontFamily::Name("icons".into()),
        ),
        (
            "mono",
            &["CascadiaMono.ttf", "consola.ttf"][..],
            FontFamily::Monospace,
        ),
    ] {
        let mut fallback = fonts
            .families
            .get(&family)
            .cloned()
            .unwrap_or_else(|| fonts.families[&FontFamily::Proportional].clone());
        if let Some(bytes) = load(candidates) {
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

#[allow(dead_code)]
pub fn symbol(code: char, size: f32) -> RichText {
    RichText::new(code.to_string()).font(icon(code, size))
}

pub fn nav(ui: &mut Ui, p: Palette, code: char, text: &str, selected: bool) -> Response {
    let enabled = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, enabled, selected, text));

    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx().clone();
        let motion = sample_motion(
            &ctx,
            r.id,
            enabled,
            r.hovered(),
            r.is_pointer_button_down_on(),
            r.has_focus(),
            selected,
        );

        let dark = p.bg.r() < 128;
        let selected_bg = p
            .panel
            .lerp_to_gamma(p.accent, if dark { 0.14 } else { 0.11 });
        let selected_hover_bg = p
            .panel
            .lerp_to_gamma(p.accent, if dark { 0.19 } else { 0.15 });
        let press_bg = p.sub.lerp_to_gamma(p.border, 0.45);

        let base_bg = Color32::TRANSPARENT
            .lerp_to_gamma(p.sub, motion.hover * (1.0 - motion.select))
            .lerp_to_gamma(
                selected_bg.lerp_to_gamma(selected_hover_bg, motion.hover),
                motion.select,
            )
            .lerp_to_gamma(press_bg, motion.press * 0.65);

        let painter = ui.painter();
        if base_bg.a() > 0 {
            painter.rect_filled(rect, CONTROL_RADIUS, base_bg);
        }

        if enabled {
            let ptr = pointer_pos_for_transition(&ctx, r.id, rect, &r, motion.hover);
            paint_pointer_sheen(
                painter,
                rect,
                ptr,
                CONTROL_RADIUS,
                p.accent.gamma_multiply(0.06),
                p.accent.gamma_multiply(0.26),
                motion.hover * (1.0 - 0.5 * motion.press),
            );
        }

        let border_alpha = (motion.hover * 0.65).max(motion.select * 0.28);
        if border_alpha > 0.01 {
            let border_color = p.border.lerp_to_gamma(p.accent, motion.select);
            painter.rect_stroke(
                rect,
                CONTROL_RADIUS,
                Stroke::new(1_f32, border_color.gamma_multiply(border_alpha)),
                StrokeKind::Inside,
            );
        }
        paint_focus_ring(painter, rect, CONTROL_RADIUS, p.accent, None, motion.focus);

        if motion.select > 0.01 {
            let bar_h = 16.0 * motion.select;
            painter.rect_filled(
                Rect::from_center_size(rect.left_center() + vec2(1.5, 0.), vec2(3., bar_h)),
                1.5,
                p.accent.gamma_multiply(motion.select),
            );
        }

        let ink = if enabled {
            p.muted
                .lerp_to_gamma(p.fg, motion.hover)
                .lerp_to_gamma(p.accent, motion.select)
        } else {
            ui.visuals().disable(p.muted)
        };
        let y_shift = 0.5 * motion.press;
        painter.text(
            rect.left_center() + vec2(20., y_shift),
            Align2::CENTER_CENTER,
            code,
            icon(code, 16.),
            ink,
        );
        let label_font = if selected {
            FontId::new(14., FontFamily::Name("bold".into()))
        } else {
            FontId::proportional(14.)
        };
        let text_clip = rect.shrink2(vec2(8., 0.));
        painter.with_clip_rect(text_clip).text(
            rect.left_center() + vec2(40., -0.5 + y_shift),
            Align2::LEFT_CENTER,
            text,
            label_font,
            ink,
        );
    }

    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let la = luminance(a);
        let lb = luminance(b);
        la.max(lb) / la.min(lb)
    }

    #[test]
    fn text_contrast_on_dashboard_surfaces() {
        for light in [true, false] {
            let p = Palette::get(light);
            let nav_selected_bg = p
                .panel
                .lerp_to_gamma(p.accent, if light { 0.11 } else { 0.14 });
            for surface in [p.bg, p.panel, p.sub, nav_selected_bg] {
                for color in [p.fg, p.muted, p.accent, p.green, p.purple, p.warn] {
                    assert!(
                        contrast_ratio(surface, color) >= 4.5,
                        "{surface:?} and {color:?}"
                    );
                }
            }
        }
        for fill in [
            rgb(0x2565d6),
            PRIMARY_COBALT_IDLE,
            PRIMARY_COBALT_HOVER,
            PRIMARY_COBALT_PRESS,
        ] {
            assert!(contrast_ratio(Color32::WHITE, fill) >= 4.5, "{fill:?}");
        }
    }

    #[test]
    fn theme_style_and_motion_stay_idle_without_continuous_repaints() {
        for light in [true, false] {
            let ctx = Context::default();
            fonts(&ctx);
            let p = Palette::get(light);
            p.apply(&ctx, light);

            if light {
                assert_eq!(p.bg, Color32::WHITE);
            } else {
                assert_eq!(p.bg, rgb(0x080808));
            }

            let style = ctx.style();
            assert!(style.spacing.scroll.floating);
            assert_eq!(style.text_styles[&TextStyle::Heading].size, 24.0);
            assert_eq!(style.text_styles[&TextStyle::Body].size, 14.5);

            // Idle frames must settle with zero continuous repaints.
            let mut button_rect = Rect::NOTHING;
            for t in [0.0, 0.05, 0.2] {
                let input = RawInput {
                    time: Some(t),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let _ = nav(ui, p, '\u{e80f}', "Genel bakış", true);
                        let _ = nav(ui, p, '\u{e713}', "Ayarlar", false);
                        button_rect = p.button(ui, "Sistem analizi", true).rect;
                        let _ = p.button(ui, "Vazgeç", false);
                    });
                });
                if t > 0.0 {
                    assert_eq!(
                        out.viewport_output[&ViewportId::ROOT].repaint_delay,
                        std::time::Duration::MAX,
                        "unexpected repaint at t={t}: {:?}",
                        ctx.repaint_causes()
                    );
                }
            }

            // When animations are enabled, hovering settles cleanly to zero repaints once complete.
            if animations_enabled(&ctx) {
                for frame in 0..16 {
                    let t = 0.25 + f64::from(frame) / 60.0;
                    let mut hover_input = RawInput {
                        time: Some(t),
                        ..Default::default()
                    };
                    if frame == 0 {
                        hover_input
                            .events
                            .push(Event::PointerMoved(button_rect.center()));
                    }
                    let out = ctx.run(hover_input, |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let _ = nav(ui, p, '\u{e80f}', "Genel bakış", true);
                            let _ = nav(ui, p, '\u{e713}', "Ayarlar", false);
                            let _ = p.button(ui, "Sistem analizi", true);
                            let _ = p.button(ui, "Vazgeç", false);
                        });
                    });
                    if frame == 15 {
                        assert_eq!(
                            out.viewport_output[&ViewportId::ROOT].repaint_delay,
                            std::time::Duration::MAX,
                            "hover failed to settle: {:?}",
                            ctx.repaint_causes()
                        );
                    }
                }
            }

            // With reduced motion (animation_time == 0), selection/hover state changes
            // settle in a single pass with zero animation repaints.
            let snap_ctx = Context::default();
            fonts(&snap_ctx);
            p.apply(&snap_ctx, light);
            snap_ctx.style_mut(|s| {
                s.animation_time = 0.0;
                s.scroll_animation = style::ScrollAnimation::none();
            });
            for (frame, selected) in [(0, false), (1, true)] {
                let input = RawInput {
                    time: Some(0.1 * f64::from(frame + 1)),
                    ..Default::default()
                };
                let out = snap_ctx.run(input, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let _ = nav(ui, p, '\u{e80f}', "Genel bakış", selected);
                        let _ = nav(ui, p, '\u{e713}', "Ayarlar", !selected);
                        let _ = p.button(ui, "Sistem analizi", true);
                        let _ = p.button(ui, "Vazgeç", false);
                    });
                });
                if frame == 1 {
                    assert_eq!(
                        out.viewport_output[&ViewportId::ROOT].repaint_delay,
                        std::time::Duration::MAX,
                        "reduced-motion toggle should not repaint: {:?}",
                        snap_ctx.repaint_causes()
                    );
                }
            }
        }
    }
}
