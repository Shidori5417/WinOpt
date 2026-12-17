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

fn action_pill(ui: &mut Ui, p: Palette, label: &str, value: &str, highlight: bool) -> bool {
    let text = format!("{label}  {value}");
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), p.fg);
    let size = vec2(galley.size().x + 18., 24.);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let painter = ui.painter();
    let fill = if hovered {
        p.sub
    } else if highlight {
        p.accent.gamma_multiply(0.12)
    } else {
        p.bg.gamma_multiply(0.55)
    };
    let stroke = if hovered || highlight {
        p.accent.gamma_multiply(if hovered { 0.85 } else { 0.45 })
    } else {
        p.border
    };
    painter.rect_filled(rect, 6., fill);
    painter.rect_stroke(rect, 6., Stroke::new(1_f32, stroke), StrokeKind::Inside);

    let label_color = if hovered || highlight {
        p.accent
    } else {
        p.muted
    };
    let val_color = if value == "—" {
        p.muted
    } else if hovered || highlight {
        p.accent
    } else {
        p.fg
    };

    let label_galley = painter.layout_no_wrap(label.to_owned(), font.clone(), label_color);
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
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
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
        let hovered = resp.hovered() || resp.has_focus();
        let painter = ui.painter();

        if divider {
            painter.hline(
                (rect.left() + 12.)..=(rect.right() - 12.),
                rect.top(),
                Stroke::new(1_f32, p.border.gamma_multiply(0.6)),
            );
        }
        if hovered {
            painter.rect_filled(rect.shrink2(vec2(2., 1.)), 5., p.sub.gamma_multiply(0.75));
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(rect.left() + 2., rect.top() + 7.),
                    vec2(2.5, rect.height() - 14.),
                ),
                1.5,
                p.accent,
            );
        }

        let cy = rect.center().y;
        painter.circle_filled(pos2(rect.left() + 14., cy), 3., state.tint);
        painter.text(
            pos2(rect.left() + 25., cy),
            Align2::LEFT_CENTER,
            PAGES[id].name,
            FontId::new(13.5, FontFamily::Name("bold".into())),
            if hovered { p.accent } else { p.fg },
        );

        painter.text(
            pos2(rect.right() - 11., cy - 0.5),
            Align2::RIGHT_CENTER,
            "›",
            FontId::proportional(17.),
            if hovered { p.accent } else { p.muted },
        );

        let frac_x = rect.right() - 25.;
        painter.text(
            pos2(frac_x, cy),
            Align2::RIGHT_CENTER,
            &state.fraction,
            FontId::proportional(12.5),
            if state.ratio.is_some() { p.fg } else { p.muted },
        );

        let show_bar = rect.width() >= 325. && state.ratio.is_some();
        let status_right = if show_bar {
            let bar_w = 38.;
            let bar_rect =
                Rect::from_min_size(pos2(frac_x - 42. - bar_w, cy - 2.), vec2(bar_w, 4.));
            painter.rect_filled(bar_rect, 2., p.sub);
            if let Some(ratio) = state.ratio {
                let fill_w = (bar_w * ratio.clamp(0., 1.)).max(if ratio > 0. { 2. } else { 0. });
                if fill_w > 0. {
                    painter.rect_filled(
                        Rect::from_min_size(bar_rect.min, vec2(fill_w, 4.)),
                        2.,
                        state.tint,
                    );
                }
            }
            bar_rect.left() - 10.
        } else if state.ratio.is_some() {
            frac_x - 44.
        } else {
            frac_x - 22.
        };

        if rect.width() >= 250. {
            painter.text(
                pos2(status_right, cy),
                Align2::RIGHT_CENTER,
                &state.status,
                FontId::proportional(12.),
                state.tint,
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
                    if ui
                        .add(Link::new(
                            RichText::new("Sistem diski").size(13.).color(p.accent),
                        ))
                        .clicked()
                    {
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
                        ui.label(bold(format!("%{:.0} dolu", used * 100.), 12.5).color(p.fg));
                        let gib = 1073741824.;
                        ui.label(
                            RichText::new(
                                format!(
                                    "{:.1} GiB boş  ·  {:.1} GiB toplam",
                                    free as f64 / gib,
                                    total as f64 / gib
                                )
                                .replace('.', ","),
                            )
                            .size(12.5)
                            .color(p.muted),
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
                let wide = ui.available_width() >= 560.;
                let draw_summary = |ui: &mut Ui| {
                    ui.label(bold("Uygulamalar", 14.).color(p.fg));
                    if let Some(s) = data {
                        let mut meta =
                            format!("{} uygulama  ·  {} hazır paket", s.total, s.presets);
                        if let Some(version) = &s.version {
                            meta.push_str(&format!("  ·  WinGet {version}"));
                        }
                        ui.label(RichText::new(meta).size(12.5).color(p.muted));
                    } else if self.apps.job.is_some() {
                        ui.label(RichText::new("WinGet taranıyor…").size(12.5).color(p.muted));
                    } else if self.apps.error.is_none() {
                        ui.label(RichText::new("Veri yok").size(12.5).color(p.muted));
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
        ui.horizontal(|ui| {
            ui.label(bold("Ayar denetimi", 17.).color(p.fg));
            if let Some(data) = &self.cats.value {
                let tweaks: usize = data.catalogs.values().map(|s| s.tweaks).sum();
                let recs: usize = data.catalogs.values().map(|s| s.recommended).sum();
                let errs: usize = data.catalogs.values().map(|s| s.errors).sum();
                ui.label(
                    RichText::new(format!("{tweaks} ayar"))
                        .size(12.5)
                        .color(p.muted),
                );
                if recs > 0 {
                    ui.label(
                        RichText::new(format!("·  {recs} öneri"))
                            .size(12.5)
                            .color(p.accent),
                    );
                }
                if errs > 0 {
                    ui.label(
                        RichText::new(format!("·  {errs} hata"))
                            .size(12.5)
                            .color(p.warn),
                    );
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if scanning {
                    if ui
                        .add(Link::new(RichText::new("Durdur").size(13.).color(p.accent)))
                        .clicked()
                    {
                        self.cancel();
                        self.paused = true;
                    }
                    ui.spinner();
                } else if ui
                    .add_enabled(
                        !busy,
                        Button::new(RichText::new("Yenile").size(13.)).min_size(vec2(0., 26.)),
                    )
                    .clicked()
                {
                    self.paused = false;
                    self.cats.done = None;
                    self.apps.done = None;
                    ui.ctx().request_repaint();
                }
            });
        });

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
}
