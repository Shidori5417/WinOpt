use crate::{panels::fold, theme::*, upgrade_report::Upgrade};
use eframe::egui::*;
use std::collections::BTreeSet;
type Report = Result<String, String>;
#[derive(Default)]
pub struct Updates {
    tab: usize,
    rows: Option<Result<Vec<Upgrade>, String>>,
    history: Option<Report>,
    windows: Option<Report>,
    selected: BTreeSet<usize>,
    search: String,
    outcome: Option<Report>,
    unknown: bool,
    checked: String,
}
impl Updates {
    pub fn receive(&mut self, args: &[String], write: bool, r: Report) {
        if args[0] == "updates" {
            self.windows = Some(r);
        } else if args[1] == "history" {
            self.history = Some(r);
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
                vec!["apps".into(), "history".into()]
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
        if self.tab != 0 {
            let report = if self.tab == 1 {
                &self.history
            } else {
                &self.windows
            };
            if let Some(r) = report {
                show(ui, p, r);
            }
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
