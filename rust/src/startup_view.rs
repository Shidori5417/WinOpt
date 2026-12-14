use crate::{panels::fold, startup_report::Record, theme::*};
use eframe::egui::*;
use std::collections::BTreeSet;

const PAGE: usize = 7;
#[derive(Default)]
pub struct Launch {
    pub refresh: bool,
    rows: Vec<Record>,
    groups: BTreeSet<String>,
    states: BTreeSet<String>,
    group: String,
    state: String,
    search: String,
    editable: bool,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    page: usize,
    target: Option<usize>,
    message: Option<Result<String, String>>,
    loaded: bool,
}
fn modes(service: bool) -> &'static [(&'static str, &'static str)] {
    if service {
        &[
            ("Otomatik", "--auto"),
            ("Otomatik (gecikmeli)", "--delayed-auto"),
            ("Elle", "--manual"),
            ("Devre dışı", "--disable"),
        ]
    } else {
        &[("Etkin", "--enable"), ("Devre dışı", "--disable")]
    }
}
fn dropdown(ui: &mut Ui, title: &str, value: &mut String, values: &BTreeSet<String>) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(title)
        .selected_text(if value.is_empty() {
            title
        } else {
            value.as_str()
        })
        .show_ui(ui, |ui| {
            changed |= ui.selectable_value(value, String::new(), title).changed();
            for v in values {
                changed |= ui.selectable_value(value, v.clone(), v).changed();
            }
        });
    changed
}
impl Launch {
    pub fn receive(&mut self, args: &[String], write: bool, result: Result<String, String>) {
        if args.get(1).is_some_and(|s| s == "--json") {
            match result.and_then(|raw| {
                serde_json::from_str::<Vec<Record>>(&raw).map_err(|e| e.to_string())
            }) {
                Ok(rows) => {
                    self.rows = rows;
                    self.loaded = true;
                    self.groups = self.rows.iter().map(|r| r.group.clone()).collect();
                    self.states = self
                        .rows
                        .iter()
                        .flat_map(|r| [&r.mode, &r.status])
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect();
                    if !self.groups.contains(&self.group) {
                        self.group.clear();
                    }
                    if !self.states.contains(&self.state) {
                        self.state.clear();
                    }
                    self.filter();
                }
                Err(e) => {
                    self.loaded = false;
                    self.message = Some(Err(e));
                }
            }
        } else if write || result.is_err() {
            self.message = Some(result);
            self.refresh = true;
        }
    }
    fn filter(&mut self) {
        self.selected.clear();
        self.target = None;
        self.page = 0;
        let q = fold(self.search.trim());
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                ((!self.editable || r.editable)
                    && (self.group.is_empty() || r.group == self.group)
                    && (self.state.is_empty() || r.mode == self.state || r.status == self.state)
                    && (q.is_empty()
                        || [
                            &r.title,
                            &r.name,
                            &r.note,
                            &r.command,
                            &r.group,
                            &r.mode,
                            &r.status,
                            &r.required,
                            &r.dependents,
                        ]
                        .iter()
                        .any(|s| fold(s).contains(&q))))
                .then_some(i)
            })
            .collect();
    }
    fn command(&self, service: bool) -> Option<Vec<String>> {
        let (mode, flag) = modes(service).get(self.target?)?;
        let mut args = vec![if service { "services" } else { "startup" }.into()];
        for &i in &self.selected {
            let r = self.rows.get(i)?;
            if !r.editable || !self.visible.contains(&i) {
                return None;
            }
            if r.mode != *mode {
                args.extend([flag.to_string(), r.name.clone()]);
            }
        }
        if args.len() == 1 {
            return None;
        }
        args.push("--yes".into());
        Some(args)
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        busy: bool,
        service: bool,
    ) -> Option<Vec<String>> {
        ui.horizontal(|ui| {
            ui.label(bold(
                if service {
                    "Servisler"
                } else {
                    "Başlangıç uygulamaları"
                },
                28.,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.message = None;
                    }
                });
            });
        });
        ui.colored_label(
            p.muted,
            if service {
                "Yalnızca isteğe bağlı servisler düzenlenebilir. Çalışan servisler durdurulmaz."
            } else {
                "Bu hesaba ait başlangıç kayıtlarını yönetin. Ortak kayıtlar salt okunurdur."
            },
        );
        if let Some(r) = &self.message {
            match r {
                Ok(s) => ui.label(s),
                Err(e) => ui.colored_label(p.warn, e),
            };
        }
        if self.refresh && !busy {
            self.refresh = false;
            self.loaded = false;
            self.rows.clear();
            self.filter();
            return Some(vec![
                if service { "services" } else { "startup" }.into(),
                "--json".into(),
            ]);
        }
        if !self.loaded {
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Kayıtlar okunuyor…");
                });
            }
            return None;
        }
        let mut submit = false;
        ui.add_enabled_ui(!busy, |ui| {
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut self.search)
                            .desired_width(192.)
                            .hint_text("Ad veya komut ara"),
                    )
                    .changed();
                changed |= dropdown(ui, "Tüm gruplar", &mut self.group, &self.groups);
                changed |= dropdown(ui, "Tüm durumlar", &mut self.state, &self.states);
                changed |= ui.checkbox(&mut self.editable, "Düzenlenebilir").changed();
            });
            if changed {
                self.filter();
            }
            let pages = self.visible.len().div_ceil(PAGE).max(1);
            let editable = self
                .visible
                .iter()
                .filter(|i| self.rows[**i].editable)
                .count();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    p.muted,
                    format!(
                        "{} / {} kayıt • {editable} düzenlenebilir",
                        self.visible.len(),
                        self.rows.len()
                    ),
                );
                if ui
                    .add_enabled(editable > 0, Button::new("Filtredekileri seç"))
                    .clicked()
                {
                    self.selected = self
                        .visible
                        .iter()
                        .copied()
                        .filter(|i| self.rows[*i].editable)
                        .collect();
                    self.target = None;
                }
                if ui
                    .add_enabled(!self.selected.is_empty(), Button::new("Temizle"))
                    .clicked()
                {
                    self.selected.clear();
                    self.target = None;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(self.page + 1 < pages, Button::new("Sonraki"))
                        .clicked()
                    {
                        self.page += 1;
                    }
                    ui.label(format!("{} / {pages}", self.page + 1));
                    if ui
                        .add_enabled(self.page > 0, Button::new("Önceki"))
                        .clicked()
                    {
                        self.page -= 1;
                    }
                });
            });
            if !self.selected.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(format!("{} seçili", self.selected.len()), 15.));
                    for (i, (name, _)) in modes(service).iter().enumerate() {
                        ui.selectable_value(&mut self.target, Some(i), *name);
                    }
                    ui.add_enabled_ui(self.command(service).is_some(), |ui| {
                        submit = p.button(ui, "Önizle", true).clicked();
                    });
                });
            }
            if self.visible.is_empty() {
                ui.label("Eşleşen kayıt bulunamadı.");
                return;
            }
            p.card().inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (pos, &idx) in self
                    .visible
                    .iter()
                    .skip(self.page * PAGE)
                    .take(PAGE)
                    .enumerate()
                {
                    let r = &self.rows[idx];
                    if pos > 0 {
                        ui.separator();
                    }
                    let mut checked = self.selected.contains(&idx);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(r.editable, Checkbox::without_text(&mut checked))
                            .changed()
                        {
                            if checked {
                                self.selected.insert(idx);
                            } else {
                                self.selected.remove(&idx);
                            }
                            self.target = None;
                        }
                        let w = ui.available_width();
                        ui.vertical(|ui| {
                            ui.set_width(w - 196.);
                            ui.add(Label::new(bold(&r.title, 15.)).truncate())
                                .on_hover_text(&r.title);
                            ui.colored_label(p.muted, if service { &r.name } else { &r.group });
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.vertical(|ui| {
                                ui.colored_label(
                                    if r.editable { p.accent } else { p.muted },
                                    &r.mode,
                                );
                                if !r.editable {
                                    ui.colored_label(p.muted, "Salt okunur");
                                }
                            });
                        });
                    });
                    ui.push_id((service, &r.group, &r.name), |ui| {
                        ui.collapsing(
                            if service {
                                format!("{} • Ayrıntılar", r.status)
                            } else {
                                "Komutu göster".into()
                            },
                            |ui| {
                                if !r.note.is_empty() {
                                    ui.label(&r.note);
                                }
                                if service {
                                    ui.label(format!(
                                        "Gereken servisler • {}\nBağlı servisler • {}",
                                        r.required, r.dependents
                                    ));
                                }
                                if !r.command.is_empty() {
                                    ui.label(&r.command);
                                }
                            },
                        );
                    });
                }
            });
        });
        if submit { self.command(service) } else { None }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_and_read_only_records_cannot_be_approved() {
        let row = |name: &str, editable: bool, mode: &str| Record {
            name: name.into(),
            mode: mode.into(),
            editable,
            status: "Çalışıyor".into(),
            ..Default::default()
        };
        let mut v = Launch {
            rows: vec![
                row("A", true, "Elle"),
                row("B", true, "Otomatik"),
                row("C", false, "Elle"),
            ],
            ..Default::default()
        };
        v.filter();
        v.selected.extend([0, 1]);
        v.target = Some(0);
        assert_eq!(
            v.command(true).unwrap(),
            ["services", "--auto", "A", "--yes"]
        );
        v.target = Some(1);
        v.rows[1].mode = "Otomatik (gecikmeli)".into();
        assert_eq!(
            v.command(true).unwrap(),
            ["services", "--delayed-auto", "A", "--yes"]
        );
        assert!(
            !modes(false)
                .iter()
                .any(|(_, flag)| *flag == "--delayed-auto")
        );
        v.selected.insert(2);
        assert!(v.command(true).is_none());
        v.state = "Elle".into();
        v.filter();
        assert!(v.selected.is_empty() && v.target.is_none());
        assert_eq!(v.visible, [0, 2]);
        v.selected.insert(1);
        v.target = Some(1);
        assert!(v.command(true).is_none());
        v.editable = true;
        v.state = "Çalışıyor".into();
        v.filter();
        assert_eq!(v.visible, [0, 1]);
        v.search = "GECİKMELİ".into();
        v.filter();
        assert_eq!(v.visible, [1]);
        v.rows[0].required = "RpcSs".into();
        v.search = "rpcss".into();
        v.filter();
        assert_eq!(v.visible, [0]);
    }
}
