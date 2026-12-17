use crate::{panels::fold, theme::*, upgrade_report::Upgrade};
use eframe::egui::*;
use std::collections::BTreeSet;
type Report = Result<String, String>;
#[derive(Default)]
pub struct Updates {
    tab: usize,
    rows: Option<Result<Vec<Upgrade>, String>>,
    history: Option<Result<crate::upgrade_report::History, String>>,
    filter: HistoryFilter,
    windows: Option<Report>,
    selected: BTreeSet<usize>,
    search: String,
    outcome: Option<Report>,
    unknown: bool,
    checked: String,
}
impl Updates {
    pub fn invalidate(&mut self) {
        self.history = None;
        self.rows = None;
        self.selected.clear();
    }
    #[cfg(feature = "image")]
    pub fn history_sample(&mut self) {
        self.tab = 1;
        self.receive(
            &["apps".into(), "history".into(), "--json".into()],
            false,
            Ok(crate::visual_test::app_history()),
        );
    }
    pub fn receive(&mut self, args: &[String], write: bool, r: Report) {
        if args.first().is_some_and(|s| s == "updates") {
            self.windows = Some(r);
        } else if args.get(1).is_some_and(|s| s == "history") {
            self.history =
                Some(r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())));
            self.filter.page = 0;
        } else if args.iter().any(|x| x == "--json") {
            self.selected.clear();
            self.checked = chrono::Local::now().format("%H:%M:%S").to_string();
            self.rows = Some(r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())));
        } else if write || r.is_err() {
            self.outcome = Some(r);
            self.selected.clear();
            self.rows = None;
            self.history = None;
        }
    }
    fn command(&self) -> Option<Vec<String>> {
        if self.selected.is_empty() {
            return None;
        }
        let rows = self.rows.as_ref()?.as_ref().ok()?;
        let mut args = vec!["apps".into(), "upgrade".into()];
        for i in &self.selected {
            let row = rows.get(*i)?;
            args.push(format!("{}:{}", row.source, row.id));
        }
        if self.unknown {
            args.push("--include-unknown".into());
        }
        args.push("--yes".into());
        Some(args)
    }
    fn read(&mut self) -> Vec<String> {
        match self.tab {
            1 => {
                self.history = None;
                vec!["apps".into(), "history".into(), "--json".into()]
            }
            2 => {
                self.windows = None;
                vec!["updates".into()]
            }
            _ => {
                self.rows = None;
                self.selected.clear();
                let mut args = vec!["apps".into(), "upgrade".into(), "--json".into()];
                if self.unknown {
                    args.push("--include-unknown".into());
                }
                args
            }
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Vec<String>> {
        let mut refresh = false;
        ui.horizontal(|ui| {
            ui.label(bold("Güncellemeler", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    refresh = p.button(ui, "Yenile", false).clicked();
                });
                if self.tab == 0 && matches!(self.rows, Some(Ok(_))) {
                    ui.colored_label(p.muted, format!("Son kontrol {}", self.checked));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["Uygulamalar", "WinGet geçmişi", "Windows geçmişi"]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.tab, i, *name);
            }
        });
        ui.add_space(6.);
        if self.tab == 0 {
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            TextEdit::singleline(&mut self.search)
                                .hint_text("Program veya kimlik ara")
                                .desired_width(230.),
                        )
                        .changed()
                    {
                        self.selected.clear();
                    }
                    refresh |= ui
                        .checkbox(&mut self.unknown, "Sürümü bilinmeyenleri dahil et")
                        .changed();
                });
            });
            if let Some(outcome) = &self.outcome {
                ui.collapsing(
                    if outcome.is_ok() {
                        "İşlem sonucu"
                    } else {
                        "İşlem tamamlanamadı"
                    },
                    |ui| show(ui, p, outcome),
                );
            }
        }
        let missing = match self.tab {
            1 => self.history.is_none(),
            2 => self.windows.is_none(),
            _ => self.rows.is_none(),
        };
        if !busy && (refresh || missing) {
            return Some(self.read());
        }
        if missing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Liste bekleniyor…");
            });
            return None;
        }
        if self.tab == 1 {
            match self.history.as_ref()? {
                Ok(data) => self.filter.draw(ui, p, data),
                Err(e) => {
                    ui.colored_label(p.warn, e);
                }
            }
            return None;
        }
        if self.tab == 2 {
            show(ui, p, self.windows.as_ref()?);
            return None;
        }
        let rows = match self.rows.as_ref()? {
            Ok(rows) => rows,
            Err(e) => {
                ui.colored_label(p.warn, e);
                return None;
            }
        };
        if rows.is_empty() {
            p.card().inner_margin(20).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(bold("Uygun güncelleme bulunamadı",18.).color(p.green));
                ui.colored_label(p.muted,"WinGet bu seçim için uygun paket bildirmedi. Windows güncellemelerini aşağıdaki bağlantıdan denetleyebilirsiniz.");
            });
            return None;
        }
        let search = fold(self.search.trim());
        let visible: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                search.is_empty()
                    || fold(&r.name).contains(&search)
                    || fold(&r.id).contains(&search)
            })
            .collect();
        let mut submit = false;
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(
                    format!(
                        "{} / {} paket • {} seçili",
                        visible.len(),
                        rows.len(),
                        self.selected.len()
                    ),
                    15.,
                ));
                if p.button(ui, "Görünenleri seç", false).clicked() {
                    self.selected.extend(visible.iter().map(|(i, _)| *i));
                }
                if p.button(ui, "Temizle", false).clicked() {
                    self.selected.clear();
                }
                ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                    submit = p.button(ui, "Güncellemeleri incele", true).clicked();
                });
            });
            p.card().inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (pos, (i, row)) in visible.into_iter().enumerate() {
                    if pos > 0 {
                        ui.separator();
                    }
                    let mut selected = self.selected.contains(&i);
                    ui.horizontal_wrapped(|ui| {
                        if ui.checkbox(&mut selected, bold(&row.name, 16.)).changed() {
                            if selected {
                                self.selected.insert(i);
                            } else {
                                self.selected.remove(&i);
                            }
                        }
                        ui.colored_label(
                            p.muted,
                            if row.current.eq_ignore_ascii_case("unknown") {
                                "Sürüm bilinmiyor"
                            } else {
                                &row.current
                            },
                        );
                        ui.colored_label(p.accent, format!("→ {}", row.target));
                    });
                    ui.colored_label(p.muted, format!("{} • {}", row.source, row.id));
                }
            });
        });
        if submit { self.command() } else { None }
    }
}
#[derive(Default)]
struct HistoryFilter {
    query: String,
    attention: bool,
    page: usize,
}
fn status(name: &str) -> (&'static str, bool) {
    match name {
        "Done" => ("Tamamlandı", false),
        "DoneRebootRequired" => ("Yeniden başlatın", true),
        "Failed" => ("Başarısız", true),
        "Unverified" => ("Doğrulanamadı", true),
        "Cancelled" => ("İptal edildi", true),
        "Skipped" => ("Atlandı", false),
        "Manual" => ("Elle kurulum", true),
        "Planned" => ("Planlandı", false),
        _ => ("Bilinmeyen sonuç", true),
    }
}
impl HistoryFilter {
    fn draw(&mut self, ui: &mut Ui, p: Palette, report: &crate::upgrade_report::History) {
        const PAGE: usize = 12;
        let rows = &report.rows;
        if report.limited || report.skipped > 0 {
            let mut notes = Vec::new();
            if report.limited {
                notes.push(format!("Son kayıtlar gösteriliyor ({} işlem).", rows.len()));
            }
            if report.skipped > 0 {
                notes.push(format!("{} bozuk kayıt atlandı.", report.skipped));
            }
            ui.colored_label(p.warn, notes.join(" "));
        }
        if rows.is_empty() {
            ui.colored_label(p.muted, "Gösterilecek WinGet işlemi yok.");
            return;
        }
        let needs = rows.iter().filter(|r| status(&r.outcome).1).count();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Paket veya kimlik ara")
                        .desired_width(224.),
                )
                .changed()
            {
                self.page = 0;
            }
            if ui
                .checkbox(
                    &mut self.attention,
                    format!("Dikkat gerektirenler ({needs})"),
                )
                .changed()
            {
                self.page = 0
            }
        });
        let query = fold(self.query.trim());
        let filtered: Vec<_> = rows
            .iter()
            .filter(|r| {
                (!self.attention || status(&r.outcome).1)
                    && (query.is_empty()
                        || fold(&r.key).contains(&query)
                        || r.package.as_ref().is_some_and(|v| fold(v).contains(&query)))
            })
            .collect();
        let pages = filtered.len().div_ceil(PAGE);
        self.page = self.page.min(pages.saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                p.muted,
                format!("{} / {} işlem", filtered.len(), rows.len()),
            );
            if pages > 1 {
                if ui
                    .add_enabled(self.page > 0, Button::new("Önceki"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!("{} / {pages}", self.page + 1));
                if ui
                    .add_enabled(self.page + 1 < pages, Button::new("Sonraki"))
                    .clicked()
                {
                    self.page += 1;
                }
            }
        });
        if filtered.is_empty() {
            ui.label("Filtreyle eşleşen işlem yok.");
            return;
        }
        p.card().inner_margin(15).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, r) in filtered
                .iter()
                .skip(PAGE * self.page)
                .take(PAGE)
                .enumerate()
            {
                if i > 0 {
                    ui.separator();
                }
                let (label, attention) = status(&r.outcome);
                let date = chrono::DateTime::parse_from_rfc3339(&r.time)
                    .map(|t| {
                        t.with_timezone(&chrono::Local)
                            .format("%d.%m.%Y  %H:%M")
                            .to_string()
                    })
                    .unwrap_or_default();
                let op = match r.op.as_str() {
                    "install" => "Kurulum",
                    "upgrade" => "Güncelleme",
                    "uninstall" => "Kaldırma",
                    _ => &r.op,
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(r.package.as_deref().unwrap_or(&r.key), 16.));
                    ui.colored_label(
                        if attention {
                            p.warn
                        } else if r.outcome == "Done" {
                            p.green
                        } else {
                            p.muted
                        },
                        label,
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.accent, op);
                    ui.colored_label(p.muted, date);
                    if let Some(sec) = r.seconds {
                        ui.colored_label(p.muted, format!("{sec:.1} sn"));
                    }
                    if let Some(n) = r.attempts.filter(|n| *n > 1) {
                        ui.colored_label(p.muted, format!("{n} deneme"));
                    }
                    if let Some(code) = r.exit_code.as_ref().filter(|_| r.outcome == "Failed") {
                        ui.monospace(code);
                    }
                });
                if r.outcome != "Done"
                    && let Some(msg) = &r.message
                {
                    ui.label(msg);
                }
            }
        });
    }
}
fn show(ui: &mut Ui, p: Palette, r: &Report) {
    match r {
        Ok(s) => ui.label(if s.trim().is_empty() {
            "Kayıt yok."
        } else {
            s
        }),
        Err(e) => ui.colored_label(p.warn, e),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_is_independent_of_updates_and_invalidated_after_writes() {
        let mut view = Updates {
            tab: 1,
            ..Default::default()
        };
        let args = view.read();
        assert_eq!(args, ["apps", "history", "--json"]);
        view.filter.page = 4;
        view.receive(&args,false,Ok(r#"{"rows":[{"time":"2026-12-14T10:00:00+03:00","op":"upgrade","key":"editör","outcome":"Unverified","verification":true}],"skipped":0,"limited":false}"#.into()));
        let history = view.history.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(history.rows.len(), 1);
        assert!(status(&history.rows[0].outcome).1);
        assert_eq!(view.filter.page, 0);
        assert!(view.rows.is_none() && view.command().is_none());
        view.invalidate();
        assert!(view.history.is_none());
        view.receive(&args, false, Ok("{".into()));
        assert!(matches!(view.history, Some(Err(_))));
    }
    #[test]
    fn only_visible_selection_reaches_preview_and_refresh_clears_it() {
        let mut view = Updates {
            unknown: true,
            ..Default::default()
        };
        let args = view.read();
        assert_eq!(args, ["apps", "upgrade", "--json", "--include-unknown"]);
        view.receive(&args,false,Ok(r#"[{"id":"One.App","name":"One","source":"winget","current":"1","target":"2"},{"id":"Two.App","name":"Two","source":"winget","current":"Unknown","target":"3"}]"#.into()));
        assert!(view.command().is_none());
        view.selected.insert(1);
        assert_eq!(
            view.command().unwrap(),
            [
                "apps",
                "upgrade",
                "winget:Two.App",
                "--include-unknown",
                "--yes"
            ]
        );
        view.read();
        assert!(view.selected.is_empty() && view.command().is_none());
    }
}
