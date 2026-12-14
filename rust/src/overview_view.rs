use crate::{
    jobs::Job,
    overview::{OverviewData, Packages},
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
const PAGES_BY_ID: [(&str, usize); 6] = [
    ("performans", 3),
    ("gaming", 4),
    ("guc", 5),
    ("gizlilik", 2),
    ("kisisellestirme", 6),
    ("ag", 7),
];
fn count(value: Option<usize>) -> String {
    value.map_or_else(|| "—".into(), |n| n.to_string())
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
    fn card(&self, col: &mut Ui, p: Palette, key: &str, id: usize) -> bool {
        let stats = self
            .cats
            .value
            .as_ref()
            .and_then(|map| map.catalogs.get(key));
        let response = p
            .card()
            .inner_margin(Margin::symmetric(11, 8))
            .show(col, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold(PAGES[id].name, 15.));
                let (ratio, hint, tint) = match stats {
                    Some(s) => {
                        let hint = if s.errors > 0 {
                            format!("{} okuma hatası", s.errors)
                        } else if s.recommended > 0 {
                            format!("{} öneri", s.recommended)
                        } else if s.applicable == 0 {
                            "Uygun ayar yok".into()
                        } else {
                            String::new()
                        };
                        (
                            s.matched as f32 / s.applicable.max(1) as f32,
                            hint,
                            if s.errors > 0 {
                                p.warn
                            } else if s.applicable > 0 && s.matched == s.applicable {
                                p.green
                            } else {
                                p.accent
                            },
                        )
                    }
                    None => (
                        0.,
                        if self.cats.job.is_some() {
                            "Denetleniyor…"
                        } else {
                            "Veri yok"
                        }
                        .into(),
                        p.muted,
                    ),
                };
                ui.add(
                    ProgressBar::new(ratio)
                        .desired_height(4.)
                        .fill(tint)
                        .animate(false),
                );
                if let Some(s) = stats.filter(|s| s.applicable > 0) {
                    let mut line = format!("{}/{} grup eşleşiyor", s.matched, s.applicable);
                    if !hint.is_empty() {
                        line.push_str(&format!("  ·  {hint}"));
                    }
                    ui.label(RichText::new(line).size(13.).color(tint));
                } else {
                    ui.colored_label(tint, hint);
                }
            })
            .response;

        let response = response.interact(Sense::click());
        if response.hovered() || response.has_focus() {
            col.painter().rect_stroke(
                response.rect,
                13,
                Stroke::new(1_f32, p.accent),
                StrokeKind::Inside,
            );
        }
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(
                "Eşleşen grup / uygulanabilir grup. Alternatif seçenekler bir kez sayılır.",
            )
            .clicked()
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
        if let Some(data) = &self.cats.value {
            ui.horizontal_wrapped(|ui| {
                if ui.link("Sistem diski").clicked() {
                    target = Some(15);
                }
                if let Some((free, total)) = data
                    .disk
                    .filter(|(free, total)| *total > 0 && free <= total)
                {
                    let used = (total - free) as f64 / total as f64;
                    ui.add(
                        ProgressBar::new(used as f32)
                            .desired_width(106.)
                            .desired_height(6.)
                            .fill(if used > 0.9 { p.warn } else { p.green }),
                    );
                    ui.label(format!("%{:.0} dolu", used * 100.));
                    let gib = 1073741824.;
                    ui.colored_label(
                        p.muted,
                        format!(
                            "{:.1} GiB boş  ·  {:.1} GiB toplam",
                            free as f64 / gib,
                            total as f64 / gib
                        )
                        .replace('.', ","),
                    );
                } else {
                    ui.colored_label(p.warn, "Disk okunamadı.");
                }
            });
        }
        let scanning = self.cats.job.is_some() || self.apps.job.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Ayar denetimi", 19.));
            if let Some(data) = &self.cats.value {
                ui.colored_label(
                    p.muted,
                    format!(
                        "{} ayar",
                        data.catalogs.values().map(|s| s.tweaks).sum::<usize>()
                    ),
                );
            }
            if scanning {
                ui.spinner();
                if ui.link("Durdur").clicked() {
                    self.cancel();
                    self.paused = true;
                }
            } else if ui.add_enabled(!busy, Button::new("Yenile")).clicked() {
                self.paused = false;
                self.cats.done = None;
                self.apps.done = None;
                ui.ctx().request_repaint();
            }
        });
        if let Some(err) = &self.cats.error {
            ui.colored_label(p.warn, err);
        }
        let n = if ui.available_width() < 610. { 2 } else { 3 };
        for row in PAGES_BY_ID.chunks(n) {
            ui.columns(n, |cols| {
                for (col, (key, id)) in cols.iter_mut().zip(row) {
                    if self.card(col, p, key, *id) {
                        target = Some(*id);
                    }
                }
            });
        }
        let compact = ui.ctx().content_rect().height() < 700.;
        p.card()
            .inner_margin(if compact { 7 } else { 12 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let data = self.apps.value.as_ref();
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold("Uygulamalar", 16.));
                    if let Some(s) = data {
                        ui.colored_label(
                            p.muted,
                            format!("{} uygulama  ·  {} hazır paket", s.total, s.presets),
                        );
                        if let Some(version) = &s.version {
                            ui.colored_label(p.muted, format!("WinGet {version}"));
                        }
                    }
                    if self.apps.job.is_some() {
                        ui.colored_label(p.muted, "WinGet taranıyor…");
                    }
                    if compact {
                        if ui
                            .link(format!("Kurulu  {}", count(data.and_then(|s| s.installed))))
                            .clicked()
                        {
                            target = Some(10);
                        }
                        if ui
                            .link(format!(
                                "Güncellemeler  {}",
                                count(data.and_then(|s| s.upgrades))
                            ))
                            .clicked()
                        {
                            target = Some(11);
                        }
                    }
                });
                if !compact {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .link(format!(
                                "Katalogdan kurulu   {}",
                                count(data.and_then(|s| s.installed))
                            ))
                            .clicked()
                        {
                            target = Some(10);
                        }
                        ui.separator();
                        if ui
                            .link(format!(
                                "Güncellemeler   {}",
                                count(data.and_then(|s| s.upgrades))
                            ))
                            .clicked()
                        {
                            target = Some(11);
                        }
                    });
                }
                if let Some(e) = &self.apps.error {
                    ui.colored_label(p.warn, e);
                }
                if let Some(data) = data {
                    for e in &data.problems {
                        ui.colored_label(p.warn, e);
                    }
                }
            });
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
}
