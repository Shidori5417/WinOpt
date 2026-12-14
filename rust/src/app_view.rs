use crate::{
    app_report::{App, Report},
    panels::fold,
    theme::*,
};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

const PAGE: usize = 8;
#[derive(Default)]
pub struct Apps {
    pub refresh: bool,
    data: Report,
    terms: Vec<String>,
    categories: BTreeSet<String>,
    selected: BTreeSet<String>,
    category: String,
    query: String,
    installed_only: bool,
    selected_only: bool,
    page: usize,
    result: Option<Result<String, String>>,
}

fn package(a: &App) -> Option<(&'static str, &str)> {
    a.winget
        .as_deref()
        .map(|s| ("winget", s))
        .or_else(|| a.msstore.as_deref().map(|s| ("msstore", s)))
}
fn preset_title(name: &str) -> &str {
    match name {
        "Temel (herkes icin)" => "Temel (herkes için)",
        "Gelistirici" => "Geliştirici",
        "Ogrenci" => "Öğrenci",
        _ => name,
    }
}
impl Apps {
    pub fn receive(&mut self, args: &[String], write: bool, result: Result<String, String>) {
        if args == ["apps", "list", "--json"] {
            match result.and_then(|s| serde_json::from_str::<Report>(&s).map_err(|e| e.to_string()))
            {
                Ok(data) => {
                    self.data = data;
                    self.terms = self
                        .data
                        .catalog
                        .apps
                        .iter()
                        .map(|a| {
                            fold(
                                &[
                                    &a.name,
                                    &a.id,
                                    &a.category,
                                    a.description.as_deref().unwrap_or_default(),
                                    a.winget.as_deref().unwrap_or_default(),
                                    a.msstore.as_deref().unwrap_or_default(),
                                ]
                                .join(" "),
                            )
                        })
                        .collect();
                    self.categories = self
                        .data
                        .catalog
                        .apps
                        .iter()
                        .map(|a| a.category.clone())
                        .collect();
                    if !self.categories.contains(&self.category) {
                        self.category.clear();
                    }
                    self.selected.retain(|id| {
                        self.data
                            .catalog
                            .apps
                            .iter()
                            .any(|a| &a.id == id && package(a).is_some())
                    });
                    if self.data.error.is_some() {
                        self.installed_only = false;
                    }
                }
                Err(e) => {
                    self.data = Report::default();
                    self.result = Some(Err(e));
                }
            }
        } else if write || result.is_err() {
            self.result = Some(result);
            if write {
                self.selected.clear();
                self.selected_only = false;
                self.refresh = true;
            }
        }
    }
    fn add_preset(&mut self, index: usize) {
        let ids = &self.data.catalog.presets[index].apps;
        for a in &self.data.catalog.apps {
            if package(a).is_some() && ids.iter().any(|id| id.eq_ignore_ascii_case(&a.id)) {
                self.selected.insert(a.id.clone());
            }
        }
        self.page = 0;
    }
    fn visible(&self) -> Vec<usize> {
        let query = fold(self.query.trim());
        self.data
            .catalog
            .apps
            .iter()
            .enumerate()
            .filter(|(i, a)| {
                (self.category.is_empty() || a.category == self.category)
                    && (!self.installed_only || self.data.installed.contains_key(&a.id))
                    && (!self.selected_only || self.selected.contains(&a.id))
                    && (query.is_empty() || self.terms[*i].contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn conflict(&self) -> Option<String> {
        let mut seen = BTreeMap::new();
        for a in &self.data.catalog.apps {
            if self.selected.contains(&a.id)
                && let Some(group) = &a.exclusive_group
                && let Some(first) = seen.insert(group, &a.name)
            {
                return Some(format!("{first} ve {} birlikte seçilemez.", a.name));
            }
        }
        None
    }
    fn request(&self, op: &str) -> Option<Vec<String>> {
        if self.data.error.is_some() || self.conflict().is_some() || self.selected.is_empty() {
            return None;
        }
        let mut args = vec!["apps".into(), op.to_string()];
        for a in &self.data.catalog.apps {
            if self.selected.contains(&a.id) {
                let (source, id) = package(a)?;
                args.push(format!("{source}:{id}"));
            }
        }
        if args.len() != self.selected.len() + 2 {
            return None;
        }
        args.push("--yes".into());
        Some(args)
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Vec<String>> {
        ui.horizontal(|ui| {
            ui.label(bold("Uygulamalar", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.result = None;
                    }
                });
            });
        });
        if let Some(r) = &self.result {
            ScrollArea::vertical()
                .id_salt("app-result")
                .max_height(105.)
                .show(ui, |ui| {
                    match r {
                        Ok(s) => ui.label(s.trim()),
                        Err(e) => ui.colored_label(p.warn, e.trim()),
                    };
                });
            if ui.link("Sonucu kapat").clicked() {
                self.result = None;
            }
        }
        if self.refresh && !busy {
            self.refresh = false;
            self.data = Report::default();
            return Some(vec!["apps".into(), "list".into(), "--json".into()]);
        }
        if self.data.catalog.apps.is_empty() {
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("WinGet paketleri ve sürümleri okunuyor…");
                });
            }
            return None;
        }
        let mut request = None;
        ui.add_enabled_ui(!busy, |ui| {
            if let Some(e) = &self.data.error {
                ui.colored_label(
                    p.warn,
                    format!("Sürümler okunamadı. İşlem için yeniden tarayın. {e}"),
                );
            }
            let mut reset = false;
            ui.horizontal_wrapped(|ui| {
                reset |= ui
                    .add(
                        TextEdit::singleline(&mut self.query)
                            .desired_width(185.)
                            .margin(7)
                            .hint_text("Ad, açıklama veya paket"),
                    )
                    .changed();
                ComboBox::from_id_salt("apps-category")
                    .width(175.)
                    .selected_text(if self.category.is_empty() {
                        "Tüm kategoriler"
                    } else {
                        &self.category
                    })
                    .show_ui(ui, |ui| {
                        reset |= ui
                            .selectable_value(&mut self.category, String::new(), "Tüm kategoriler")
                            .changed();
                        for cat in &self.categories {
                            reset |= ui
                                .selectable_value(&mut self.category, cat.clone(), cat)
                                .changed();
                        }
                    });
                reset |= ui
                    .add_enabled(
                        self.data.error.is_none(),
                        Checkbox::new(&mut self.installed_only, "Yalnız kurulu"),
                    )
                    .changed();
                reset |= ui
                    .checkbox(&mut self.selected_only, "Yalnız seçilenler")
                    .changed();
            });
            if reset {
                self.page = 0;
            }
            ui.horizontal_wrapped(|ui| {
                ComboBox::from_id_salt("apps-preset")
                    .width(150.)
                    .selected_text("Hazır paket ekle")
                    .show_ui(ui, |ui| {
                        for i in 0..self.data.catalog.presets.len() {
                            let pr = &self.data.catalog.presets[i];
                            if ui
                                .selectable_label(
                                    false,
                                    format!("{}  ·  {}", preset_title(&pr.title), pr.apps.len()),
                                )
                                .on_hover_text(pr.apps.join(", "))
                                .clicked()
                            {
                                self.add_preset(i);
                            }
                        }
                    });
                ui.label(bold(format!("{} seçili", self.selected.len()), 16.));
                let installed = self
                    .selected
                    .iter()
                    .filter(|id| self.data.installed.contains_key(*id))
                    .count();
                let conflict = self.conflict();
                let ready = conflict.is_none() && self.data.error.is_none();
                for (op, title, count) in [
                    ("install", "Yükle", self.selected.len() - installed),
                    ("uninstall", "Kaldır", installed),
                ] {
                    ui.add_enabled_ui(ready && count > 0, |ui| {
                        if p.button(ui, &format!("{title} ({count})"), op == "install")
                            .clicked()
                        {
                            request = self.request(op);
                        }
                    });
                }
                if ui
                    .add_enabled(!self.selected.is_empty(), Button::new("Temizle"))
                    .clicked()
                {
                    self.selected.clear();
                    self.selected_only = false;
                }
            });
            if let Some(e) = self.conflict() {
                ui.colored_label(p.warn, e);
            }
            let visible = self.visible();
            let hidden = self.selected.len()
                - visible
                    .iter()
                    .filter(|&&i| self.selected.contains(&self.data.catalog.apps[i].id))
                    .count();
            let pages = visible.len().div_ceil(PAGE).max(1);
            self.page = self.page.min(pages - 1);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    p.muted,
                    format!(
                        "{} / {} uygulama",
                        visible.len(),
                        self.data.catalog.apps.len()
                    ),
                );
                if self.data.error.is_none() {
                    ui.colored_label(p.green, format!("{} kurulu", self.data.installed.len()));
                }
                if hidden > 0 {
                    ui.colored_label(p.warn, format!("{hidden} seçim filtre dışında"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(self.page + 1 < pages, Button::new("Sonraki"))
                        .clicked()
                    {
                        self.page += 1;
                        reset = true;
                    }
                    ui.label(format!("{} / {pages}", self.page + 1));
                    if ui
                        .add_enabled(self.page > 0, Button::new("Önceki"))
                        .clicked()
                    {
                        self.page -= 1;
                        reset = true;
                    }
                });
            });
            if visible.is_empty() {
                ui.label("Bu filtrelere uyan uygulama yok.");
            }
            let mut scroll = ScrollArea::vertical()
                .id_salt("app-cards")
                .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 8.).max(205.));
            if reset {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show(ui, |ui| {
                for &i in visible.iter().skip(self.page * PAGE).take(PAGE) {
                    let a = &self.data.catalog.apps[i];
                    let mut selected = self.selected.contains(&a.id);
                    let pkg = package(a);
                    p.card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    pkg.is_some(),
                                    Checkbox::new(&mut selected, bold(&a.name, 16.)),
                                )
                                .changed()
                            {
                                if selected {
                                    self.selected.insert(a.id.clone());
                                } else {
                                    self.selected.remove(&a.id);
                                }
                            }
                            ui.colored_label(p.muted, &a.category);
                            if let Some(v) = self.data.installed.get(&a.id) {
                                ui.colored_label(p.green, format!("Kurulu  {v}"));
                            }
                            match pkg {
                                Some(("msstore", id)) => {
                                    ui.colored_label(p.accent, format!("Store · {id}"))
                                }
                                Some((_, id)) => ui.colored_label(p.muted, id),
                                None => ui.colored_label(p.warn, "Elle kurulum"),
                            };
                            if let Some(url) = &a.homepage
                                && url.starts_with("https://")
                            {
                                ui.hyperlink_to("Web sitesi", url);
                            }
                        });
                        if let Some(desc) = &a.description {
                            ui.label(desc);
                        }
                        if let Some(note) = &a.note {
                            ui.colored_label(p.warn, note);
                        }
                    });
                }
            });
        });
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Apps {
        let report = Report {
            catalog: serde_json::from_str(include_str!("../../catalogs/apps/uygulamalar.json"))
                .unwrap(),
            installed: BTreeMap::from([("chrome".into(), "1.2.3".into())]),
            error: None,
        };
        let mut screen = Apps::default();
        screen.receive(
            &["apps".into(), "list".into(), "--json".into()],
            false,
            Ok(serde_json::to_string(&report).unwrap()),
        );
        screen
    }
    #[test]
    fn presets_are_additive_and_only_packages_can_be_queued() {
        let mut s = screen();
        s.selected.insert("chrome".into());
        s.add_preset(0);
        assert!(s.selected.contains("chrome") && s.selected.contains("firefox"));
        let count = s.selected.len();
        s.add_preset(0);
        assert_eq!(s.selected.len(), count);
        s.installed_only = true;
        assert_eq!(s.visible().len(), 1);
        let jobs = s.request("install").unwrap();
        assert_eq!(jobs.len(), count + 3);
        let preview = crate::desktop::preview(&jobs).unwrap();
        assert!(!preview.contains(&"--yes".into()) && preview.contains(&"--dry-run".into()));
        assert!(preview.ends_with(&["--snapshot".into(), "new".into()]));
        s.selected.insert("bip".into());
        assert!(s.request("install").is_none());
    }
    #[test]
    fn filtered_conflicts_and_unavailable_inventory_block_actions() {
        let mut s = screen();
        s.selected.extend(["firefox".into(), "firefox-tr".into()]);
        s.query = "MOZİLLA.Firefox.tr".into();
        assert_eq!(s.visible().len(), 1);
        assert!(s.conflict().is_some());
        assert!(s.request("install").is_none());
        s.selected.remove("firefox");
        assert!(s.request("uninstall").is_some());
        s.data.error = Some("missing".into());
        assert!(s.request("uninstall").is_none());
    }
}
