use crate::{
    power_report::{Diagnostic, Power},
    theme::*,
};
use eframe::egui::*;

#[derive(Default)]
pub struct PowerView {
    pub refresh: bool,
    diagnostics: bool,
    overview: Option<Result<Power, String>>,
    reports: Option<Result<Vec<Diagnostic>, String>>,
}
impl PowerView {
    pub fn request(&mut self) -> Vec<String> {
        self.refresh = false;
        if self.diagnostics {
            self.reports = None;
            vec!["lab".into(), "power".into(), "--json".into()]
        } else {
            self.overview = None;
            vec!["battery".into(), "--json".into()]
        }
    }
    pub fn receive(&mut self, args: &[String], r: Result<String, String>) {
        if args.first().is_some_and(|s| s == "battery") {
            self.overview =
                Some(r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())));
        } else {
            self.reports =
                Some(r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())));
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> bool {
        let mut open = false;
        ui.horizontal(|ui| {
            ui.label(bold("Pil ve güç", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                open = p.button(ui, "Güç yönetimi", true).clicked();
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                    }
                });
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let first = ui
                    .selectable_value(&mut self.diagnostics, false, "Etkin plan")
                    .changed();
                let second = ui
                    .selectable_value(&mut self.diagnostics, true, "Uyku ve güç raporları")
                    .changed();
                if first || second {
                    self.refresh = true;
                }
            });
        });
        if self.refresh {
            ui.spinner();
            return open;
        }
        if self.diagnostics {
            match &self.reports {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    ui.colored_label(p.warn, e);
                }
                Some(Ok(rows)) => diagnostics(ui, p, rows),
            }
        } else {
            match &self.overview {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    ui.colored_label(p.warn, e);
                }
                Some(Ok(data)) => overview(ui, p, data),
            }
        }
        open
    }
}
fn overview(ui: &mut Ui, p: Palette, data: &Power) {
    let source = match data.plugged {
        Some(true) => "Prize bağlı",
        Some(false) => "Pilde",
        None => "Bilinmiyor",
    };
    let saver = match data.saver {
        Some(true) => "Açık",
        Some(false) => "Kapalı",
        None => "Bilinmiyor",
    };
    let name = data.plan.as_deref().unwrap_or("Okunamadı");
    let short = name.rsplit_once(" (").map_or(name, |(n, _)| n);
    ui.columns(3, |cols| {
        for (col, (title, value, color)) in cols.iter_mut().zip([
            ("Etkin plan", short, p.accent),
            ("Güç kaynağı", source, p.green),
            ("Enerji tasarrufu", saver, p.purple),
        ]) {
            p.card().inner_margin(13).show(col, |ui| {
                ui.set_width(ui.available_width());
                ui.colored_label(p.muted, title);
                ui.add(Label::new(bold(value, 19.).color(color)).truncate())
                    .on_hover_text(if title == "Etkin plan" { name } else { value });
            });
        }
    });
    match &data.batteries {
        Err(e) => {
            ui.colored_label(p.warn, format!("Pil bilgisi okunamadı. {e}"));
        }
        Ok(rows) if rows.is_empty() => {
            ui.colored_label(
                p.muted,
                "Pil algılanmadı. Pille çalışma sütunu, planda kayıtlı değerleri gösterir.",
            );
        }
        Ok(rows) => {
            for row in rows {
                p.card().inner_margin(12).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(bold(&row.name, 16.));
                        ui.label(&row.status);
                        if let Some(n) = row.minutes {
                            ui.colored_label(
                                p.muted,
                                format!("Tahmini kalan süre • {} sa {} dk", n / 60, n % 60),
                            );
                        }
                    });
                    if let Some(n) = row.charge {
                        ui.add(
                            ProgressBar::new(n as f32 / 100.)
                                .text(format!("%{n}"))
                                .fill(if n <= 15 { p.warn } else { p.green }),
                        );
                    } else {
                        ui.colored_label(p.muted, "Pil yüzdesi bilinmiyor.");
                    }
                });
            }
        }
    }
    if let Err(e) = &data.plan {
        ui.colored_label(p.warn, e);
    }
    match &data.settings {
        Err(e) => {
            ui.colored_label(p.warn, e);
        }
        Ok(rows) => {
            p.card().inner_margin(16).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold("Plan ayarları", 18.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Plan kimliğini kopyala").clicked() {
                            ui.ctx().copy_text(
                                name.rsplit_once(" (")
                                    .map_or(name, |(_, id)| id.trim_end_matches(')'))
                                    .to_owned(),
                            );
                        }
                    });
                });
                ui.add_space(6.);
                let width = ui.available_width();
                Grid::new("energy-values")
                    .num_columns(3)
                    .spacing([10., 10.])
                    .striped(true)
                    .show(ui, |ui| {
                        for (label, fraction) in
                            [("Ayar", 0.43), ("Prizde", 0.26), ("Pille çalışma", 0.24)]
                        {
                            ui.allocate_ui_with_layout(
                                vec2(width * fraction, 20.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_width(width * fraction);
                                    ui.colored_label(p.muted, label);
                                },
                            );
                        }
                        ui.end_row();
                        for row in rows {
                            ui.label(&row.title);
                            for (value, active) in [
                                (&row.ac, data.plugged == Some(true)),
                                (&row.dc, data.plugged == Some(false)),
                            ] {
                                match value {
                                    Ok(v) => {
                                        ui.label(bold(v, 14.).color(if active {
                                            p.accent
                                        } else {
                                            p.fg
                                        }));
                                    }
                                    Err(e) => {
                                        ui.colored_label(p.warn, "Okunamadı").on_hover_text(e);
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        }
    }
}
fn diagnostics(ui: &mut Ui, p: Palette, rows: &[Diagnostic]) {
    ui.colored_label(
        p.muted,
        "Windows güç raporları • Bazı sorgular için yönetici izni gerekebilir.",
    );
    for row in rows {
        p.card().inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = if row.result.is_ok() {
                &row.title
            } else {
                &format!("{} • Okunamadı", row.title)
            };
            CollapsingHeader::new(bold(title, 16.).color(if row.result.is_ok() {
                p.fg
            } else {
                p.warn
            }))
            .id_salt(&row.option)
            .default_open(row.option == "/list")
            .show(ui, |ui| {
                let text = match &row.result {
                    Ok(s) | Err(s) => s,
                };
                ui.horizontal(|ui| {
                    ui.colored_label(p.muted, format!("powercfg {}", row.option));
                    if ui.small_button("Kopyala").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                });
                if text.is_empty() {
                    ui.label("Windows çıktı döndürmedi.");
                } else {
                    ui.label(text);
                }
            });
        });
    }
}
