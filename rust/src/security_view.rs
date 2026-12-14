use crate::{security_report::Item, theme::*};
use eframe::egui::*;
#[derive(Default)]
pub struct SecurityView {
    pub refresh: bool,
    rows: Option<Result<Vec<Item>, String>>,
    checked: String,
}
impl SecurityView {
    pub fn receive(&mut self, r: Result<String, String>) {
        self.rows = Some(r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())));
        self.checked = chrono::Local::now().format("%H:%M:%S").to_string();
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) {
        ui.horizontal(|ui| {
            ui.label(bold("Güvenlik", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        ui.ctx().request_repaint();
                    }
                });
                if matches!(self.rows, Some(Ok(_))) {
                    ui.colored_label(p.muted, format!("Son kontrol {}", self.checked));
                }
            });
        });
        ui.colored_label(
            p.muted,
            "Salt okunur özet • Üçüncü taraf antivirüsleri kapsamaz.",
        );
        ui.add_space(10.);
        match &self.rows {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Koruma durumu okunuyor…");
                });
            }
            Some(Err(e)) => {
                ui.colored_label(p.warn, e);
            }
            Some(Ok(rows)) => {
                p.card().inner_margin(16).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (index, row) in rows.iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        ui.horizontal(|ui| {
                            let width = ui.available_width();
                            ui.vertical(|ui| {
                                ui.set_width(width - 125.);
                                ui.label(bold(&row.name, 15.));
                                ui.colored_label(p.muted, &row.detail);
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let color = match row.enabled {
                                    Some(true) => p.green,
                                    Some(false) => p.warn,
                                    None if row.state == "Bilinmiyor" => p.muted,
                                    None => p.accent,
                                };
                                ui.label(bold(&row.state, 15.).color(color));
                            });
                        });
                    }
                });
            }
        }
    }
    pub fn start(&mut self) {
        self.rows = None;
        self.refresh = false;
    }
}
