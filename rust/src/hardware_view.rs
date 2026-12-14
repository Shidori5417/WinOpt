use crate::theme::*;
use eframe::egui::*;
type Item = (String, Vec<String>, bool);
#[derive(Default)]
pub struct Hardware {
    pub refresh: bool,
    rows: Vec<Item>,
    time: String,
    error: Option<String>,
    copied: bool,
}
impl Hardware {
    pub fn receive(&mut self, result: Result<String, String>) {
        self.copied = false;
        match result.and_then(|s| {
            serde_json::from_str::<Vec<Item>>(&s)
                .map_err(|e| format!("Donanım yanıtı okunamadı • {e}"))
        }) {
            Ok(rows) if rows.iter().any(|r| r.2 && !r.1.is_empty()) => {
                self.rows = rows;
                self.time = chrono::Local::now().format("%H:%M:%S").to_string();
                self.error = None;
            }
            Ok(_) => self.error = Some("Bileşen bilgisi alınamadı.".into()),
            Err(e) => self.error = Some(e),
        }
    }
    fn summary(&self) -> String {
        self.rows
            .iter()
            .filter(|r| r.2)
            .map(|(label, items, _)| format!("{label} • {}", items.join(" • ")))
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) {
        ui.label(bold("Donanım", 26.));
        ui.colored_label(p.muted,"Seri numaraları ve cihaz kimlikleri sorgulanmaz. Özet yalnızca okunan bileşenleri içerir.");
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!busy, Button::new("Yenile")).clicked() {
                self.refresh = true;
            }
            if ui
                .add_enabled(!busy && !self.rows.is_empty(), Button::new("Özeti kopyala"))
                .clicked()
            {
                ui.ctx().copy_text(self.summary());
                self.copied = true;
            }
            if self.copied {
                ui.colored_label(p.green, "Kopyalandı");
            }
            if !self.time.is_empty() {
                ui.colored_label(p.muted, format!("Son tarama  ·  {}", self.time));
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(p.warn, e);
            if !self.rows.is_empty() {
                ui.label("Son başarılı tarama gösteriliyor.");
            }
        }
        if self.rows.is_empty() && busy {
            ui.label("Donanım okunuyor…");
        }
        let mut rows = self.rows.iter().peekable();
        while let Some((label, items, ok)) = rows.next() {
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let render = |ui: &mut Ui, parts: &[String], valid: bool| {
                    if let Some((title, details)) = parts.split_first() {
                        ui.label(bold(title, 16.).color(if valid { p.fg } else { p.warn }));
                        if !details.is_empty() {
                            ui.colored_label(p.muted, details.join("  ·  "));
                        }
                    }
                };
                let mut body = |ui: &mut Ui| {
                    render(ui, items, *ok);
                    while let Some((_, parts, valid)) = rows.next_if(|r| &r.0 == label) {
                        ui.separator();
                        render(ui, parts, *valid);
                    }
                };
                if ui.available_width() > 540. {
                    ui.horizontal_top(|ui| {
                        ui.add_sized([122., 23.], Label::new(bold(label, 15.).color(p.accent)));
                        ui.vertical(&mut body);
                    });
                } else {
                    ui.label(bold(label, 15.).color(p.accent));
                    body(ui);
                }
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_results_and_refresh_failure() {
        let mut h = Hardware::default();
        h.receive(Ok(r#"[["Bellek",["8 GiB","A"],true],["Bellek",["8 GiB","B"],true],["BIOS",["error"],false]]"#.into()));
        assert_eq!(h.summary(), "Bellek • 8 GiB • A\r\nBellek • 8 GiB • B");
        h.receive(Err("WMI".into()));
        assert!(h.error.is_some());
        assert_eq!(h.rows.len(), 3);
    }
}
