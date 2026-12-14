use crate::{
    installed_report::{Inventory, fold, matches},
    theme::*,
};
use eframe::egui::*;
const KINDS: [&str; 4] = ["Tümü", "Win32", "MSI", "Store"];
const PAGE: usize = 6;
#[derive(Default)]
pub struct Programs {
    pub refresh: bool,
    data: Option<Inventory>,
    selected: Option<usize>,
    query: String,
    kind: usize,
    by_size: bool,
    page: usize,
    visible: Vec<usize>,
    message: Option<Result<String, String>>,
}
impl Programs {
    pub fn start(&mut self) {
        self.refresh = false;
        self.data = None;
        self.visible.clear();
        self.selected = None;
    }
    fn filter(&mut self) {
        self.selected = None;
        self.page = 0;
        self.visible.clear();
        let Some(data) = &self.data else { return };
        let search = fold(&self.query);
        self.visible
            .extend(data.items.iter().enumerate().filter_map(|(idx, r)| {
                ((self.kind == 0 || r.kind == KINDS[self.kind])
                    && (matches(&r.name, &r.publisher, &search) || fold(&r.key).contains(&search)))
                .then_some(idx)
            }));
        if self.by_size {
            self.visible
                .sort_by_key(|i| std::cmp::Reverse(data.items[*i].bytes));
        }
    }
    pub fn receive(&mut self, args: &[String], write: bool, result: Result<String, String>) {
        if args.get(1).is_some_and(|s| s == "installed") {
            match result.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
                Ok(data) => {
                    self.data = Some(data);
                    self.filter();
                }
                Err(e) => {
                    self.data = None;
                    self.message = Some(Err(e));
                }
            }
        } else {
            self.refresh = write || result.is_err();
            self.message = if !write && result.is_ok() {
                None
            } else {
                Some(result)
            };
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<(String, String)> {
        let mut request = None;
        ui.horizontal(|ui| {
            ui.label(bold("Yüklü programlar", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.message = None;
                        ui.ctx().request_repaint();
                    }
                });
            });
        });
        if let Some(msg) = &self.message {
            match msg {
                Ok(s) => ui.colored_label(p.green, s),
                Err(e) => ui.colored_label(p.warn, e),
            };
        }
        if self.data.is_none() {
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Programlar taranıyor…");
                });
            }
            return None;
        }
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(205.)
                        .hint_text("Program veya yayıncı ara"),
                )
                .changed();
            for (i, name) in KINDS.iter().enumerate() {
                changed |= ui.selectable_value(&mut self.kind, i, *name).changed();
            }
            changed |= ui.checkbox(&mut self.by_size, "Önce büyükler").changed();
        });
        if changed {
            self.filter();
        }
        let data = self.data.as_ref()?;
        for warning in data.warnings.iter().take(2) {
            ui.colored_label(p.warn, warning);
        }
        let pages = self.visible.len().div_ceil(PAGE).max(1);
        ui.horizontal(|ui| {
            ui.colored_label(
                p.muted,
                format!(
                    "{} / {} program • Boyutlar tahminidir.",
                    self.visible.len(),
                    data.items.len()
                ),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(self.page + 1 < pages, Button::new("Sonraki"))
                    .clicked()
                {
                    self.page += 1;
                    self.selected = None;
                }
                ui.label(format!("{} / {pages}", self.page + 1));
                if ui
                    .add_enabled(self.page > 0, Button::new("Önceki"))
                    .clicked()
                {
                    self.page -= 1;
                    self.selected = None;
                }
            });
        });
        if self.visible.is_empty() {
            ui.label("Eşleşen program bulunamadı.");
            return None;
        }
        p.card().inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (pos, &idx) in self
                .visible
                .iter()
                .skip(self.page * PAGE)
                .take(PAGE)
                .enumerate()
            {
                let r = &data.items[idx];
                let selected = self.selected == Some(idx);
                if pos > 0 {
                    ui.separator();
                }
                let w = ui.available_width();
                let resp = ui
                    .horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(w - 230.);
                            ui.add(
                                Label::new(bold(&r.name, 15.).color(if selected {
                                    p.accent
                                } else {
                                    p.fg
                                }))
                                .truncate(),
                            )
                            .on_hover_text(&r.name);
                            let meta = [r.publisher.as_str(), r.version.as_str()]
                                .into_iter()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" • ");
                            ui.add(Label::new(RichText::new(meta).color(p.muted)).truncate());
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_sized(
                                [85., 26.],
                                Label::new(
                                    RichText::new(if r.removable { &r.size } else { "Korumalı" })
                                        .color(p.muted),
                                ),
                            );
                            ui.add_sized(
                                [54., 26.],
                                Label::new(RichText::new(&r.kind).color(p.accent)),
                            );
                            ui.add_sized(
                                [55., 26.],
                                Label::new(if selected { "Seçildi" } else { "Seç" }),
                            );
                        });
                    })
                    .response
                    .interact(Sense::click());
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.selected = (!selected).then_some(idx);
                    self.message = None;
                }
            }
        });
        if let Some(idx) = self.selected {
            let r = &data.items[idx];
            ui.label(bold(&r.name, 16.));
            ui.colored_label(
                p.muted,
                format!(
                    "{} • {} • {}",
                    if r.scope == "user" {
                        "Bu hesap"
                    } else {
                        "Tüm kullanıcılar"
                    },
                    r.size,
                    r.key
                ),
            );
            if r.removable {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Kaldırmayı incele", true).clicked() {
                        request = Some((r.id.clone(), r.name.clone()));
                    }
                });
            } else {
                ui.colored_label(
                    p.warn,
                    "Korumalı veya tek bir kaldırma hedefi doğrulanamadı.",
                );
            }
        } else {
            ui.colored_label(p.muted, "Ayrıntılar için bir program seçin.");
        }
        request
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_report::Program;
    #[test]
    fn filter_sort_and_scan_clear_old_target() {
        let row = |kind: &str, name: &str, bytes| Program {
            kind: kind.into(),
            name: name.into(),
            bytes,
            publisher: "İzmir Yazılım".into(),
            ..Default::default()
        };
        let mut view = Programs {
            selected: Some(1),
            page: 8,
            by_size: true,
            query: "IZMIR YAZILIM".into(),
            data: Some(Inventory {
                items: vec![row("MSI", "A", 1), row("Store", "B", 3), row("MSI", "C", 2)],
                warnings: vec![],
            }),
            ..Default::default()
        };
        view.filter();
        assert_eq!(view.visible, [1, 2, 0]);
        assert_eq!(view.selected, None);
        assert_eq!(view.page, 0);
        view.kind = 2;
        view.selected = Some(1);
        view.filter();
        assert_eq!(view.visible, [2, 0]);
        assert!(view.selected.is_none());
        view.selected = Some(2);
        view.start();
        assert!(view.selected.is_none() && view.visible.is_empty() && view.data.is_none());
    }
    #[test]
    fn refresh_inventory_after_write_or_invalid_target() {
        for (write, result, refresh) in [
            (false, Ok("preview".into()), false),
            (false, Err("stale".into()), true),
            (true, Ok("removed".into()), true),
            (true, Err("failed".into()), true),
        ] {
            let mut view = Programs::default();
            view.receive(&["apps".into(), "remove-installed".into()], write, result);
            assert_eq!(view.refresh, refresh);
        }
    }
}
