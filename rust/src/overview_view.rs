use crate::{
    jobs::Job,
    overview::{OverviewData, Packages, Summary},
    pages::PAGES,
    theme::*,
};
use eframe::egui::*;
use serde::de::DeserializeOwned;
use std::time::{Duration, Instant};

struct Scan<T> {
    job: Option<Job>,
    value: Option<T>,
    error: Option<String>,
    done: Option<Instant>,
}

impl<T> Default for Scan<T> {
    fn default() -> Self {
        Self {
            job: None,
            value: None,
            error: None,
            done: None,
        }
    }
}

impl<T: DeserializeOwned> Scan<T> {
    fn poll(&mut self, ctx: &Context, apps: bool) {
        if let Some(job) = &self.job {
            if let Some(result) = job.poll() {
                self.job = None;
                self.done = Some(Instant::now());
                match result.and_then(|raw| {
                    serde_json::from_str(&raw)
                        .map_err(|_| "Özet okunamadı. Yeniden deneyin.".to_owned())
                }) {
                    Ok(v) => {
                        self.value = Some(v);
                        self.error = None;
                    }
                    Err(e) => {
                        self.error = Some(e);
                        self.value = None;
                    }
                }
            }
            return;
        }
        if self.done.is_some() {
            return;
        }
        self.error = None;
        self.value = None;
        let mut args = vec!["overview".into()];
        if apps {
            args.push("--apps".into());
        }
        args.push("--json".into());
        self.job = Some(Job::new(ctx, args, false));
    }

    fn cancel(&mut self) {
        if self.job.take().is_some() {
            self.done = None;
        }
    }
}

#[derive(Default)]
pub struct Overview {
    cats: Scan<OverviewData>,
    apps: Scan<Packages>,
    paused: bool,
}

const GROUPS: [(&str, &[(&str, usize)]); 2] = [
    (
        "SİSTEM VE PERFORMANS",
        &[("performans", 3), ("gaming", 4), ("guc", 5)],
    ),
    (
        "GİZLİLİK VE ORTAM",
        &[("gizlilik", 2), ("kisisellestirme", 6), ("ag", 7)],
    ),
];

fn count(value: Option<usize>) -> String {
    value.map_or_else(|| "—".into(), |n| n.to_string())
}

struct CatalogState {
    ratio: Option<f32>,
    fraction: String,
    status: String,
    tint: Color32,
}

fn catalog_state(
    stats: Option<&Summary>,
    scanning: bool,
    failed: bool,
    p: Palette,
) -> CatalogState {
    match stats {
        Some(s) => {
            let ratio = (s.applicable > 0).then(|| s.matched as f32 / s.applicable as f32);
            let fraction = if s.applicable > 0 {
                format!("{}/{}", s.matched, s.applicable)
            } else {
                "—".into()
            };
            let (status, tint) = if s.errors > 0 {
                (format!("{} hata", s.errors), p.warn)
            } else if s.applicable == 0 {
                ("Uygun ayar yok".into(), p.muted)
            } else if s.matched == s.applicable {
                ("Uyumlu".into(), p.green)
            } else if s.recommended > 0 {
                (format!("{} öneri", s.recommended), p.accent)
            } else {
                ("Kısmi".into(), p.fg)
            };
            CatalogState {
                ratio,
                fraction,
                status,
                tint,
            }
        }
        None => CatalogState {
            ratio: None,
            fraction: "—".into(),
            status: if scanning {
                "Denetleniyor…"
            } else if failed {
                "Okunamadı"
            } else {
                "Veri yok"
            }
            .into(),
            tint: if !scanning && failed { p.warn } else { p.muted },
        },
    }
}

fn action_pill_size(painter: &Painter, label: &str, value: &str) -> Vec2 {
    let text = format!("{label}  {value}");
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.5), Color32::WHITE);
    vec2(
        (galley.size().x + 20.).max(32.),
        (galley.size().y + 12.).max(32.),
    )
}

fn action_pill(ui: &mut Ui, p: Palette, label: &str, value: &str, highlight: bool) -> bool {
    let font = FontId::proportional(12.5);
    let size = action_pill_size(ui.painter(), label, value);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        let value_desc = if value == "—" { "veri yok" } else { value };
        WidgetInfo::labeled(WidgetType::Button, true, format!("{label}: {value_desc}"))
    });
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }

    if ui.is_rect_visible(rect) {
        let motion = sample_motion(
            ui.ctx(),
            resp.id,
            true,
            resp.hovered(),
            resp.is_pointer_button_down_on(),
            resp.has_focus(),
        );
        let active = resp.hovered() || resp.has_focus();
        let painter = ui.painter();
        let fill = if active {
            p.sub
        } else if highlight {
            p.accent.gamma_multiply(0.12)
        } else {
            p.bg.gamma_multiply(0.55)
        };
        let stroke = if active || highlight {
            p.accent.gamma_multiply(if active { 0.85 } else { 0.45 })
        } else {
            p.border
        };
        painter.rect_filled(rect, 6., fill);
        painter.rect_stroke(rect, 6., Stroke::new(1_f32, stroke), StrokeKind::Inside);
        paint_focus_ring(painter, rect, 6., p.accent, None, motion.focus);

        let label_color = if active || highlight {
            p.accent
        } else {
            p.muted
        };
        let val_color = if value == "—" {
            p.muted
        } else if active || highlight {
            p.accent
        } else {
            p.fg
        };

        let label_galley = painter.layout_no_wrap(label.to_owned(), font, label_color);
        let val_galley = painter.layout_no_wrap(
            value.to_owned(),
            FontId::new(12.5, FontFamily::Name("bold".into())),
            val_color,
        );
        let gap = 6.;
        let total_w = label_galley.size().x + gap + val_galley.size().x;
        let start_x = rect.center().x - total_w * 0.5;
        painter.galley(
            pos2(start_x, rect.center().y - label_galley.size().y * 0.5),
            label_galley,
            label_color,
        );
        painter.galley(
            pos2(
                start_x + total_w - val_galley.size().x,
                rect.center().y - val_galley.size().y * 0.5,
            ),
            val_galley,
            val_color,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn static_scan_indicator(ui: &mut Ui, p: Palette) {
    let label = "Taranıyor…";
    let font = FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.muted);
    let icon_w = 14.;
    let gap = 6.;
    let size = vec2(icon_w + gap + galley.size().x, galley.size().y.max(18.));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = pos2(rect.left() + icon_w * 0.5, rect.center().y);
        painter.circle_stroke(
            center,
            5.0,
            Stroke::new(1.5_f32, p.accent.gamma_multiply(0.75)),
        );
        painter.circle_filled(center, 2.0, p.accent);
        painter.galley(
            pos2(
                rect.left() + icon_w + gap,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            p.muted,
        );
    }
}

impl Overview {
    #[cfg(feature = "image")]
    pub fn ready(&self) -> bool {
        self.cats.done.is_some() && self.apps.done.is_some()
    }

    pub fn cpu_detail(&self) -> String {
        self.cats
            .value
            .as_ref()
            .and_then(|s| s.logical_processors)
            .map_or_else(String::new, |n| format!("  ·  {n} mantıksal işlemci"))
    }

    fn setting_row(
        &self,
        ui: &mut Ui,
        p: Palette,
        key: &str,
        id: usize,
        compact: bool,
        divider: bool,
    ) -> bool {
        let stats = self
            .cats
            .value
            .as_ref()
            .and_then(|map| map.catalogs.get(key));
        let state = catalog_state(stats, self.cats.job.is_some(), self.cats.error.is_some(), p);
        let row_h = if compact { 34. } else { 40. };
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
        resp.widget_info(|| {
            let desc = if state.fraction == "—" {
                format!("{} — {}", PAGES[id].name, state.status)
            } else {
                format!("{} — {}, {}", PAGES[id].name, state.status, state.fraction)
            };
            WidgetInfo::labeled(WidgetType::Button, true, desc)
        });
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }

        if ui.is_rect_visible(rect) {
            let motion = sample_motion(
                ui.ctx(),
                resp.id,
                true,
                resp.hovered(),
                resp.is_pointer_button_down_on(),
                resp.has_focus(),
            );
            let active = resp.hovered() || resp.has_focus();
            let painter = ui.painter();

            if divider {
                painter.hline(
                    (rect.left() + 12.)..=(rect.right() - 12.),
                    rect.top(),
                    Stroke::new(1_f32, p.border.gamma_multiply(0.6)),
                );
            }
            if active {
                let hover_fill = if p.bg.r() < 128 {
                    rgb(0x202024)
                } else {
                    rgb(0xe8e8ec)
                };
                painter.rect_filled(rect.shrink2(vec2(2., 1.)), 5., hover_fill);
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left() + 2., rect.top() + 7.),
                        vec2(2.5, rect.height() - 14.),
                    ),
                    1.5,
                    p.accent,
                );
            }
            paint_focus_ring(
                painter,
                rect.shrink2(vec2(2., 1.)),
                5.,
                p.accent,
                None,
                motion.focus,
            );

            let cy = rect.center().y;
            painter.circle_filled(pos2(rect.left() + 14., cy), 3., state.tint);

            painter.text(
                pos2(rect.right() - 11., cy - 0.5),
                Align2::RIGHT_CENTER,
                "›",
                FontId::proportional(17.),
                if active { p.accent } else { p.muted },
            );

            let frac_x = rect.right() - 25.;
            let frac_galley = painter.layout_no_wrap(
                state.fraction.clone(),
                FontId::proportional(12.5),
                if state.ratio.is_some() { p.fg } else { p.muted },
            );
            let frac_left = frac_x - frac_galley.size().x;
            painter.galley(
                pos2(frac_left, cy - frac_galley.size().y * 0.5),
                frac_galley,
                if state.ratio.is_some() { p.fg } else { p.muted },
            );

            let title_font = FontId::new(13.5, FontFamily::Name("bold".into()));
            let title_color = if active { p.accent } else { p.fg };
            let full_title =
                painter.layout_no_wrap(PAGES[id].name.to_owned(), title_font.clone(), title_color);
            let status_galley =
                painter.layout_no_wrap(state.status.clone(), FontId::proportional(12.), state.tint);

            let title_x = rect.left() + 25.;
            let min_gap = 10.;
            let needed_for_title = title_x + full_title.size().x + min_gap;
            let bar_w = 38.;
            let bar_gap = 10.;
            let status_gap = 10.;

            let bar_left = frac_left - bar_gap - bar_w;
            let status_right_with_bar = bar_left - status_gap;
            let show_bar = state.ratio.is_some()
                && status_right_with_bar - status_galley.size().x >= needed_for_title;

            let (status_right, show_status) = if show_bar {
                (status_right_with_bar, true)
            } else {
                let right = frac_left - status_gap;
                (right, right - status_galley.size().x >= needed_for_title)
            };

            if show_bar {
                let bar_rect = Rect::from_min_size(pos2(bar_left, cy - 2.), vec2(bar_w, 4.));
                painter.rect_filled(bar_rect, 2., p.sub);
                if let Some(ratio) = state.ratio {
                    let fill_w =
                        (bar_w * ratio.clamp(0., 1.)).max(if ratio > 0. { 2. } else { 0. });
                    if fill_w > 0. {
                        painter.rect_filled(
                            Rect::from_min_size(bar_rect.min, vec2(fill_w, 4.)),
                            2.,
                            state.tint,
                        );
                    }
                }
            }

            let status_w = status_galley.size().x;
            if show_status {
                let status_left = status_right - status_w;
                painter.galley(
                    pos2(status_left, cy - status_galley.size().y * 0.5),
                    status_galley,
                    state.tint,
                );
            }

            let right_bound = if show_status {
                status_right - status_w - min_gap
            } else {
                frac_left - min_gap
            };
            let max_title_w = (right_bound - title_x).max(24.);
            let title_galley = if full_title.size().x <= max_title_w {
                full_title
            } else {
                let mut job = text::LayoutJob::simple_singleline(
                    PAGES[id].name.to_owned(),
                    title_font,
                    title_color,
                );
                job.wrap = text::TextWrapping::truncate_at_width(max_title_w);
                painter.layout_job(job)
            };
            painter.galley(
                pos2(title_x, cy - title_galley.size().y * 0.5),
                title_galley,
                title_color,
            );
        }

        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(
                "Eşleşen grup / uygulanabilir grup. Alternatif seçenekler bir kez sayılır.",
            )
            .clicked()
    }

    fn draw_disk_strip(&self, ui: &mut Ui, p: Palette) -> Option<usize> {
        let data = self.cats.value.as_ref()?;
        let mut target = None;
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1_f32, p.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let link = ui.add(Link::new(
                        RichText::new("Sistem diski").size(13.).color(p.accent),
                    ));
                    if link.gained_focus() {
                        link.scroll_to_me(None);
                    }
                    if link.clicked() {
                        target = Some(15);
                    }
                    if let Some((free, total)) = data
                        .disk
                        .filter(|(free, total)| *total > 0 && free <= total)
                    {
                        let used = (total - free) as f64 / total as f64;
                        let (bar_rect, _) = ui.allocate_exact_size(vec2(92., 14.), Sense::hover());
                        let track = Rect::from_center_size(bar_rect.center(), vec2(92., 5.));
                        ui.painter().rect_filled(track, 2.5, p.sub);
                        let fill_w = (92. * used as f32).clamp(0., 92.);
                        if fill_w > 0. {
                            ui.painter().rect_filled(
                                Rect::from_min_size(track.min, vec2(fill_w, 5.)),
                                2.5,
                                if used > 0.9 { p.warn } else { p.accent },
                            );
                        }
                        ui.add(
                            Label::new(bold(format!("%{:.0} dolu", used * 100.), 12.5).color(p.fg))
                                .wrap_mode(TextWrapMode::Extend),
                        );
                        let gib = 1073741824.;
                        ui.add(
                            Label::new(
                                RichText::new(
                                    format!("{:.1} GiB boş", free as f64 / gib).replace('.', ","),
                                )
                                .size(12.5)
                                .color(p.muted),
                            )
                            .wrap_mode(TextWrapMode::Extend),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(
                                    format!("·  {:.1} GiB toplam", total as f64 / gib)
                                        .replace('.', ","),
                                )
                                .size(12.5)
                                .color(p.muted),
                            )
                            .wrap_mode(TextWrapMode::Extend),
                        );
                    } else {
                        ui.label(RichText::new("Disk okunamadı.").size(12.5).color(p.warn));
                    }
                });
            });
        target
    }

    fn draw_groups(&self, ui: &mut Ui, p: Palette, compact: bool) -> Option<usize> {
        let mut target = None;
        let two_cols = ui.available_width() >= 610.;
        let render_group = |ui: &mut Ui, title: &str, items: &[(&str, usize)]| -> Option<usize> {
            let mut hit = None;
            let mut grp_matched = 0usize;
            let mut grp_applicable = 0usize;
            if let Some(data) = &self.cats.value {
                for (key, _) in items {
                    if let Some(s) = data.catalogs.get(*key) {
                        grp_matched += s.matched;
                        grp_applicable += s.applicable;
                    }
                }
            }
            Frame::new()
                .fill(p.panel)
                .stroke(Stroke::new(1_f32, p.border))
                .corner_radius(8)
                .inner_margin(Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let header_h = if compact { 24. } else { 28. };
                    let (hdr, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), header_h), Sense::hover());
                    ui.painter().text(
                        pos2(hdr.left() + 12., hdr.center().y),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::new(11., FontFamily::Name("bold".into())),
                        p.muted,
                    );
                    if self.cats.value.is_some() && grp_applicable > 0 {
                        ui.painter().text(
                            pos2(hdr.right() - 12., hdr.center().y),
                            Align2::RIGHT_CENTER,
                            format!("{grp_matched}/{grp_applicable}"),
                            FontId::proportional(11.5),
                            p.muted,
                        );
                    }
                    ui.painter()
                        .hline(hdr.x_range(), hdr.bottom(), Stroke::new(1_f32, p.border));
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (idx, (key, id)) in items.iter().enumerate() {
                        if self.setting_row(ui, p, key, *id, compact, idx > 0) {
                            hit = Some(*id);
                        }
                    }
                });
            hit
        };

        if two_cols {
            ui.columns(2, |cols| {
                for (col, (title, items)) in cols.iter_mut().zip(GROUPS) {
                    if let Some(id) = render_group(col, title, items) {
                        target = Some(id);
                    }
                }
            });
        } else {
            for (title, items) in GROUPS {
                if let Some(id) = render_group(ui, title, items) {
                    target = Some(id);
                }
            }
        }
        target
    }

    fn draw_apps_strip(&self, ui: &mut Ui, p: Palette, compact: bool) -> Option<usize> {
        let mut target = None;
        let data = self.apps.value.as_ref();
        let installed = count(data.and_then(|s| s.installed));
        let upgrades_num = data.and_then(|s| s.upgrades);
        let upgrades = count(upgrades_num);
        let has_upgrades = upgrades_num.is_some_and(|n| n > 0);

        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1_f32, p.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(12, if compact { 7 } else { 9 }))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let meta_text = if let Some(s) = data {
                    let mut meta = format!("{} uygulama  ·  {} hazır paket", s.total, s.presets);
                    if let Some(version) = &s.version {
                        meta.push_str(&format!("  ·  WinGet {version}"));
                    }
                    Some((meta, p.muted))
                } else if self.apps.job.is_some() {
                    Some(("WinGet taranıyor…".into(), p.muted))
                } else if self.apps.error.is_none() {
                    Some(("Veri yok".into(), p.muted))
                } else {
                    None
                };

                let title_w = ui
                    .painter()
                    .layout_no_wrap(
                        "Uygulamalar".into(),
                        FontId::new(14., FontFamily::Name("bold".into())),
                        p.fg,
                    )
                    .size()
                    .x;
                let meta_w = meta_text.as_ref().map_or(0., |(t, _)| {
                    ui.spacing().item_spacing.x
                        + ui.painter()
                            .layout_no_wrap(t.clone(), FontId::proportional(12.5), p.muted)
                            .size()
                            .x
                });
                let pills_w = action_pill_size(ui.painter(), "Kurulu", &installed).x
                    + ui.spacing().item_spacing.x
                    + action_pill_size(ui.painter(), "Güncellemeler", &upgrades).x;
                let wide = title_w + meta_w + pills_w + 28. <= ui.available_width();

                let draw_summary = |ui: &mut Ui| {
                    ui.add(
                        Label::new(bold("Uygulamalar", 14.).color(p.fg))
                            .wrap_mode(TextWrapMode::Extend),
                    );
                    if let Some(s) = data {
                        ui.add(
                            Label::new(
                                RichText::new(format!("{} uygulama", s.total))
                                    .size(12.5)
                                    .color(p.muted),
                            )
                            .wrap_mode(TextWrapMode::Extend),
                        );
                        ui.add(
                            Label::new(
                                RichText::new(format!("·  {} hazır paket", s.presets))
                                    .size(12.5)
                                    .color(p.muted),
                            )
                            .wrap_mode(TextWrapMode::Extend),
                        );
                        if let Some(version) = &s.version {
                            ui.add(
                                Label::new(
                                    RichText::new(format!("·  WinGet {version}"))
                                        .size(12.5)
                                        .color(p.muted),
                                )
                                .wrap_mode(TextWrapMode::Extend),
                            );
                        }
                    } else if let Some((meta, color)) = &meta_text {
                        ui.add(
                            Label::new(RichText::new(meta).size(12.5).color(*color))
                                .wrap_mode(TextWrapMode::Extend),
                        );
                    }
                };

                if wide {
                    ui.horizontal(|ui| {
                        draw_summary(ui);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if action_pill(ui, p, "Güncellemeler", &upgrades, has_upgrades) {
                                target = Some(11);
                            }
                            if action_pill(ui, p, "Kurulu", &installed, false) {
                                target = Some(10);
                            }
                        });
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        draw_summary(ui);
                    });
                    ui.horizontal_wrapped(|ui| {
                        if action_pill(ui, p, "Kurulu", &installed, false) {
                            target = Some(10);
                        }
                        if action_pill(ui, p, "Güncellemeler", &upgrades, has_upgrades) {
                            target = Some(11);
                        }
                    });
                }

                if let Some(e) = &self.apps.error {
                    ui.label(RichText::new(e).size(12.5).color(p.warn));
                }
                if let Some(data) = data {
                    for e in &data.problems {
                        ui.label(RichText::new(e).size(12.5).color(p.warn));
                    }
                }
            });
        target
    }

    pub fn enter(&mut self) {
        if self
            .cats
            .done
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(300))
        {
            self.cats.done = None;
        }
        if self
            .apps
            .done
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(300))
        {
            self.apps.done = None;
        }
    }

    pub fn cancel(&mut self) {
        self.cats.cancel();
        self.apps.cancel();
    }

    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<usize> {
        let mut target = None;
        if !busy && !self.paused {
            self.cats.poll(ui.ctx(), false);
            self.apps.poll(ui.ctx(), true);
        }

        if let Some(dest) = self.draw_disk_strip(ui, p) {
            target = Some(dest);
        }

        let scanning = self.cats.job.is_some() || self.apps.job.is_some();
        let animated = motion_enabled(ui.ctx());
        let stats_summary = self.cats.value.as_ref().map(|data| {
            let tweaks: usize = data.catalogs.values().map(|s| s.tweaks).sum();
            let recs: usize = data.catalogs.values().map(|s| s.recommended).sum();
            let errs: usize = data.catalogs.values().map(|s| s.errors).sum();
            (tweaks, recs, errs)
        });

        let header_left_w = {
            let painter = ui.painter();
            let mut w = painter
                .layout_no_wrap(
                    "Ayar denetimi".into(),
                    FontId::new(17., FontFamily::Name("bold".into())),
                    p.fg,
                )
                .size()
                .x;
            if let Some((tweaks, recs, errs)) = stats_summary {
                let gap = ui.spacing().item_spacing.x;
                w += gap
                    + painter
                        .layout_no_wrap(
                            format!("{tweaks} ayar"),
                            FontId::proportional(12.5),
                            p.muted,
                        )
                        .size()
                        .x;
                if recs > 0 {
                    w += gap
                        + painter
                            .layout_no_wrap(
                                format!("·  {recs} öneri"),
                                FontId::proportional(12.5),
                                p.accent,
                            )
                            .size()
                            .x;
                }
                if errs > 0 {
                    w += gap
                        + painter
                            .layout_no_wrap(
                                format!("·  {errs} hata"),
                                FontId::proportional(12.5),
                                p.warn,
                            )
                            .size()
                            .x;
                }
            }
            w
        };
        let header_right_w = if scanning {
            let stop_w = ui
                .painter()
                .layout_no_wrap("Durdur".into(), FontId::proportional(14.), p.fg)
                .size()
                .x
                + 28.;
            let status_w = if animated {
                24.
            } else {
                20. + ui
                    .painter()
                    .layout_no_wrap("Taranıyor…".into(), FontId::proportional(12.5), p.muted)
                    .size()
                    .x
            };
            stop_w + ui.spacing().item_spacing.x + status_w
        } else {
            ui.painter()
                .layout_no_wrap("Yenile".into(), FontId::proportional(14.), p.fg)
                .size()
                .x
                + 28.
        };

        let draw_header_left = |ui: &mut Ui| {
            ui.add(
                Label::new(bold("Ayar denetimi", 17.).color(p.fg)).wrap_mode(TextWrapMode::Extend),
            );
            if let Some((tweaks, recs, errs)) = stats_summary {
                ui.add(
                    Label::new(
                        RichText::new(format!("{tweaks} ayar"))
                            .size(12.5)
                            .color(p.muted),
                    )
                    .wrap_mode(TextWrapMode::Extend),
                );
                if recs > 0 {
                    ui.add(
                        Label::new(
                            RichText::new(format!("·  {recs} öneri"))
                                .size(12.5)
                                .color(p.accent),
                        )
                        .wrap_mode(TextWrapMode::Extend),
                    );
                }
                if errs > 0 {
                    ui.add(
                        Label::new(
                            RichText::new(format!("·  {errs} hata"))
                                .size(12.5)
                                .color(p.warn),
                        )
                        .wrap_mode(TextWrapMode::Extend),
                    );
                }
            }
        };

        let mut stop_clicked = false;
        let mut refresh_clicked = false;
        if header_left_w + header_right_w + 24. <= ui.available_width() {
            ui.horizontal(|ui| {
                draw_header_left(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if scanning {
                        stop_clicked = p.button(ui, "Durdur", false).clicked();
                        if animated {
                            ui.spinner();
                        } else {
                            static_scan_indicator(ui, p);
                        }
                    } else {
                        refresh_clicked = ui
                            .add_enabled_ui(!busy, |ui| p.button(ui, "Yenile", false))
                            .inner
                            .clicked();
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                draw_header_left(ui);
            });
            ui.horizontal_wrapped(|ui| {
                if scanning {
                    if animated {
                        ui.spinner();
                    } else {
                        static_scan_indicator(ui, p);
                    }
                    stop_clicked = p.button(ui, "Durdur", false).clicked();
                } else {
                    refresh_clicked = ui
                        .add_enabled_ui(!busy, |ui| p.button(ui, "Yenile", false))
                        .inner
                        .clicked();
                }
            });
        }

        if stop_clicked {
            self.cancel();
            self.paused = true;
        } else if refresh_clicked {
            self.paused = false;
            self.cats.done = None;
            self.apps.done = None;
            ui.ctx().request_repaint();
        }

        if let Some(err) = &self.cats.error {
            ui.label(RichText::new(err).size(12.5).color(p.warn));
        }

        let compact = ui.ctx().content_rect().height() < 700.;
        if let Some(dest) = self.draw_groups(ui, p, compact) {
            target = Some(dest);
        }
        if let Some(dest) = self.draw_apps_strip(ui, p, compact) {
            target = Some(dest);
        }

        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_refreshes_only_expired_data() {
        let mut panel = Overview::default();
        panel.cats.done = Some(Instant::now() - Duration::from_secs(301));
        panel.apps.done = Some(Instant::now());
        panel.enter();
        assert!(panel.cats.done.is_none() && panel.apps.done.is_some());
        panel.invalidate();
        assert!(panel.apps.done.is_none());
    }

    #[test]
    fn incomplete_counts_are_not_zero() {
        assert_eq!(count(None), "—");
        assert_eq!(count(Some(0)), "0");
    }

    #[test]
    fn cancellation_disconnects_late_overview_results() {
        let ctx = Context::default();
        let mut panel = Overview::default();
        panel.cats.job = Some(Job::spawn(&ctx, vec![], false, |_, _| Ok("{}".into())));
        panel.cancel();
        assert!(
            panel.cats.job.is_none() && panel.cats.value.is_none() && panel.cats.done.is_none()
        );
    }

    #[test]
    fn catalog_states_distinguish_missing_not_applicable_and_zero_matches() {
        let p = Palette::get(false);

        let missing = catalog_state(None, false, false, p);
        assert_eq!(missing.fraction, "—");
        assert_eq!(missing.status, "Veri yok");
        assert!(missing.ratio.is_none());

        let scanning = catalog_state(None, true, false, p);
        assert_eq!(scanning.status, "Denetleniyor…");

        let not_applicable = catalog_state(
            Some(&Summary {
                tweaks: 4,
                applicable: 0,
                matched: 0,
                recommended: 0,
                errors: 0,
            }),
            false,
            false,
            p,
        );
        assert_eq!(not_applicable.fraction, "—");
        assert_eq!(not_applicable.status, "Uygun ayar yok");
        assert!(not_applicable.ratio.is_none());

        let zero_matched = catalog_state(
            Some(&Summary {
                tweaks: 8,
                applicable: 8,
                matched: 0,
                recommended: 3,
                errors: 0,
            }),
            false,
            false,
            p,
        );
        assert_eq!(zero_matched.fraction, "0/8");
        assert_eq!(zero_matched.status, "3 öneri");
        assert_eq!(zero_matched.ratio, Some(0.));

        let full = catalog_state(
            Some(&Summary {
                tweaks: 5,
                applicable: 5,
                matched: 5,
                recommended: 0,
                errors: 0,
            }),
            false,
            false,
            p,
        );
        assert_eq!(full.fraction, "5/5");
        assert_eq!(full.status, "Uyumlu");
        assert_eq!(full.ratio, Some(1.));
    }

    fn populated_overview() -> Overview {
        let mut catalogs = std::collections::BTreeMap::new();
        for (key, summary) in [
            (
                "performans",
                Summary {
                    tweaks: 10,
                    applicable: 8,
                    matched: 5,
                    recommended: 3,
                    errors: 0,
                },
            ),
            (
                "gaming",
                Summary {
                    tweaks: 6,
                    applicable: 6,
                    matched: 6,
                    recommended: 0,
                    errors: 0,
                },
            ),
            (
                "guc",
                Summary {
                    tweaks: 5,
                    applicable: 5,
                    matched: 2,
                    recommended: 2,
                    errors: 1,
                },
            ),
            (
                "gizlilik",
                Summary {
                    tweaks: 12,
                    applicable: 10,
                    matched: 7,
                    recommended: 3,
                    errors: 0,
                },
            ),
            (
                "kisisellestirme",
                Summary {
                    tweaks: 4,
                    applicable: 0,
                    matched: 0,
                    recommended: 0,
                    errors: 0,
                },
            ),
            (
                "ag",
                Summary {
                    tweaks: 8,
                    applicable: 8,
                    matched: 4,
                    recommended: 4,
                    errors: 0,
                },
            ),
        ] {
            catalogs.insert(key.to_owned(), summary);
        }

        let mut panel = Overview::default();
        panel.cats.done = Some(Instant::now());
        panel.cats.value = Some(OverviewData {
            disk: Some((128 * 1024 * 1024 * 1024, 512 * 1024 * 1024 * 1024)),
            logical_processors: Some(16),
            catalogs,
        });
        panel.apps.done = Some(Instant::now());
        panel.apps.value = Some(Packages {
            total: 120,
            presets: 15,
            version: Some("v1.10.340".into()),
            installed: Some(84),
            upgrades: Some(4),
            problems: vec![],
        });
        panel
    }

    fn collect_text_shapes(shapes: &[epaint::ClippedShape], out: &mut Vec<(Rect, String)>) {
        fn walk(shape: &Shape, out: &mut Vec<(Rect, String)>) {
            match shape {
                Shape::Text(t) => {
                    out.push((t.visual_bounding_rect(), t.galley.text().to_owned()));
                }
                Shape::Vec(v) => {
                    for item in v {
                        walk(item, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, out);
        }
    }

    #[test]
    fn action_pill_and_refresh_meet_minimum_hit_target_size() {
        fn collect_control_rects(shapes: &[epaint::ClippedShape], out: &mut Vec<Rect>) {
            fn walk(shape: &Shape, out: &mut Vec<Rect>) {
                match shape {
                    Shape::Rect(r)
                        if r.corner_radius == CornerRadius::same(6)
                            && r.fill != Color32::TRANSPARENT =>
                    {
                        out.push(r.rect);
                    }
                    Shape::Vec(v) => {
                        for item in v {
                            walk(item, out);
                        }
                    }
                    _ => {}
                }
            }
            for cs in shapes {
                walk(&cs.shape, out);
            }
        }

        for light in [true, false] {
            let ctx = Context::default();
            fonts(&ctx);
            let p = Palette::get(light);
            p.apply(&ctx, light);

            let mut panel = populated_overview();
            let mut pill_rect = Rect::NOTHING;
            let mut refresh_rect = Rect::NOTHING;
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
                    time: Some(0.1),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let _ = panel.draw(ui, p, false);
                        let _ = action_pill(ui, p, "Kısa", "1", false);
                        pill_rect = ui.min_rect();
                        refresh_rect = p.button(ui, "Yenile", false).rect;
                    });
                },
            );
            assert!(
                pill_rect.width() >= 32.0 && pill_rect.height() >= 32.0,
                "action_pill size too small: {pill_rect:?}"
            );
            assert!(
                refresh_rect.width() >= 32.0 && refresh_rect.height() >= 32.0,
                "refresh button size too small: {refresh_rect:?}"
            );

            let mut control_rects = Vec::new();
            collect_control_rects(&out.shapes, &mut control_rects);
            assert!(control_rects.len() >= 3);
            for rect in control_rects {
                assert!(
                    rect.width() >= 32.0 && rect.height() >= 32.0,
                    "overview control hit target < 32px: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn narrow_viewports_have_no_overlapping_text_or_overflow() {
        for width in [280.0_f32, 340.0, 480.0, 620.0] {
            for scanning in [false, true] {
                let ctx = Context::default();
                fonts(&ctx);
                let p = Palette::get(true);
                p.apply(&ctx, true);
                ctx.style_mut(|s| {
                    s.animation_time = 0.0;
                    s.scroll_animation = style::ScrollAnimation::none();
                });

                let mut panel = populated_overview();
                if scanning {
                    panel.cats.job = Some(Job::spawn(&ctx, vec![], false, |_, _| {
                        std::thread::sleep(Duration::from_millis(50));
                        Ok("{}".into())
                    }));
                }

                let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0));
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(0.1),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            let _ = panel.draw(ui, p, false);
                        });
                    },
                );
                panel.cancel();

                let mut texts = Vec::new();
                collect_text_shapes(&out.shapes, &mut texts);
                assert!(!texts.is_empty());

                for (r, txt) in &texts {
                    assert!(
                        r.right() <= width + 1.0,
                        "text '{txt}' overflowed width {width}: {r:?}"
                    );
                }

                for i in 0..texts.len() {
                    for j in (i + 1)..texts.len() {
                        let (a, ta) = &texts[i];
                        let (b, tb) = &texts[j];
                        let y_overlap = a.bottom().min(b.bottom()) - a.top().max(b.top());
                        let x_overlap = a.right().min(b.right()) - a.left().max(b.left());
                        assert!(
                            !(y_overlap > 3.0 && x_overlap > 1.0),
                            "text overlap at width={width} scanning={scanning}: '{ta}' {a:?} vs '{tb}' {b:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn overview_keyboard_focus_scrolls_emits_widget_info_and_paints_focus_ring() {
        fn has_accent_focus_ring(shapes: &[epaint::ClippedShape], accent: Color32) -> bool {
            shapes.iter().any(|cs| {
                match &cs.shape {
                Shape::Rect(r) => r.stroke.width >= 1.5 && r.stroke.color == accent,
                Shape::Vec(v) => v.iter().any(|s| {
                    matches!(s, Shape::Rect(r) if r.stroke.width >= 1.5 && r.stroke.color == accent)
                }),
                _ => false,
            }
            })
        }

        let ctx = Context::default();
        fonts(&ctx);
        let p = Palette::get(false);
        p.apply(&ctx, false);
        ctx.style_mut(|s| {
            s.animation_time = 0.0;
            s.scroll_animation = style::ScrollAnimation::none();
        });

        let mut panel = populated_overview();
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(680.0, 140.0));

        let mut hit_setting_row = false;
        let mut hit_action_pill = false;
        let mut saw_focus_ring = false;
        let mut scrolled_past_top = false;

        for step in 0..16 {
            let mut input = RawInput {
                screen_rect: Some(viewport),
                time: Some(0.1 * f64::from(step + 1)),
                ..Default::default()
            };
            if step > 0 {
                input.events.push(Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        let _ = panel.draw(ui, p, false);
                        let offset_y = ui.clip_rect().top() - ui.min_rect().top();
                        if offset_y > 10.0 {
                            scrolled_past_top = true;
                        }
                    });
                });
            });

            for ev in &out.platform_output.events {
                if let output::OutputEvent::FocusGained(info) = ev
                    && info.typ == WidgetType::Button
                    && info.enabled
                {
                    let label = info.label.as_deref().unwrap_or("");
                    if label.starts_with("Performans —") || label.starts_with("Kişiselleştirme —")
                    {
                        hit_setting_row = true;
                        saw_focus_ring |= has_accent_focus_ring(&out.shapes, p.accent);
                    }
                    if label.starts_with("Kurulu:") || label.starts_with("Güncellemeler:") {
                        hit_action_pill = true;
                        saw_focus_ring |= has_accent_focus_ring(&out.shapes, p.accent);
                    }
                }
            }
        }

        assert!(
            hit_setting_row,
            "setting_row should receive keyboard focus with WidgetInfo"
        );
        assert!(
            hit_action_pill,
            "action_pill should receive keyboard focus with WidgetInfo"
        );
        assert!(saw_focus_ring, "expected accent focus ring when focused");
        assert!(
            scrolled_past_top,
            "expected ScrollArea to scroll focused controls into view"
        );
    }

    #[test]
    fn reduced_motion_and_low_power_use_static_indicator_without_continuous_repaints() {
        let ctx = Context::default();
        fonts(&ctx);
        let p = Palette::get(true);
        p.apply(&ctx, true);
        // Low power & reduced motion both set animation_time to 0.0.
        ctx.style_mut(|s| {
            s.animation_time = 0.0;
            s.scroll_animation = style::ScrollAnimation::none();
        });

        let mut panel = Overview::default();
        panel.apps.done = Some(Instant::now());
        panel.cats.job = Some(Job::spawn(&ctx, vec![], false, |_, _| {
            std::thread::sleep(Duration::from_millis(300));
            Ok("{}".into())
        }));

        let mut saw_static_indicator = false;
        for (frame, t) in [0.1, 0.25, 0.4].into_iter().enumerate() {
            let out = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                    time: Some(t),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let _ = panel.draw(ui, p, false);
                    });
                },
            );

            let mut texts = Vec::new();
            collect_text_shapes(&out.shapes, &mut texts);
            if texts.iter().any(|(_, txt)| txt == "Taranıyor…") {
                saw_static_indicator = true;
            }

            if frame > 0 {
                assert_eq!(
                    out.viewport_output[&ViewportId::ROOT].repaint_delay,
                    std::time::Duration::MAX,
                    "low power / reduced motion scan must not continuously repaint at frame {frame}: {:?}",
                    ctx.repaint_causes()
                );
            }
        }

        panel.cancel();
        assert!(
            saw_static_indicator,
            "expected static 'Taranıyor…' indicator instead of spinner"
        );
    }
}
