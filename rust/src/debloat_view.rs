use crate::{debloat_report::*, panels::fold, theme::*};
use eframe::egui::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Debloat {
    pub refresh: bool,
    history: bool,
    log: Option<History>,
    packages: BTreeMap<String, Package>,
    selected: BTreeSet<&'static str>,
    source: Option<usize>,
    profile: usize,
    group: Option<&'static str>,
    search: String,
    include_missing: bool,
    selected_only: bool,
    loaded: bool,
    message: Option<Result<String, String>>,
}

fn store(ui: &mut Ui, family: &str) {
    if APPS.iter().any(|a| a.4.eq_ignore_ascii_case(family)) && ui.link("Store’da aç").clicked()
    {
        let uri: Vec<_> = format!("ms-windows-store://pdp/?PFN={family}")
            .encode_utf16()
            .chain([0])
            .collect();
        let result = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                windows_sys::w!("open"),
                uri.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            ) as usize
        };
        if result <= 32 {
            ui.label("Store açılamadı.");
        }
    }
}
impl Debloat {
    pub fn enter(&mut self) {
        self.history = false;
        self.refresh = true;
        self.message = None;
    }

    pub fn receive(&mut self, args: &[String], write: bool, r: Result<String, String>) {
        if args.get(1).is_some_and(|s| s == "--json") {
            self.loaded = false;
        }
        if args.last().is_some_and(|a| a == "--json") {
            let result = if args.get(1).is_some_and(|a| a == "--history") {
                r.and_then(|s| serde_json::from_str::<History>(&s).map_err(|e| e.to_string()))
                    .map(|log| self.log = Some(log))
            } else {
                r.and_then(|s| serde_json::from_str::<Vec<Package>>(&s).map_err(|e| e.to_string()))
                    .map(|list| {
                        self.packages = list.into_iter().map(|a| (a.name.clone(), a)).collect();
                        self.loaded = true;
                    })
            };
            if let Err(e) = result {
                self.message = Some(Err(e));
            }
        } else if write || r.is_err() {
            self.message = Some(r);
            self.refresh = true;
        }
    }
    fn allowed(&self, name: &str) -> bool {
        self.packages.get(name).is_some_and(|a| a.removable)
    }
    fn choices(&self) -> BTreeSet<&'static str> {
        PROFILES[self.profile]
            .names
            .iter()
            .copied()
            .filter(|n| self.allowed(n))
            .collect()
    }
    fn prepare(&mut self) {
        let choices = self.choices();
        if choices.is_empty() {
            return;
        }
        self.selected = choices;
        self.source = Some(self.profile);
        self.group = None;
        self.search.clear();
        self.include_missing = false;
        self.selected_only = false;
        self.message = None;
    }
    fn request(&self) -> Option<Vec<String>> {
        if !self.loaded
            || self.history
            || self.selected.is_empty()
            || self.selected.iter().any(|name| !self.allowed(name))
        {
            return None;
        }
        let mut args = vec![
            "debloat".into(),
            "--only".into(),
            self.selected.iter().copied().collect::<Vec<_>>().join(","),
            "--remove".into(),
            "--yes".into(),
        ];
        if let Some(id) = self.source {
            args.extend(["--source".into(), PROFILES[id].id.into()]);
        }
        Some(args)
    }
    fn visible(&self) -> Vec<usize> {
        let query = fold(self.search.trim());
        APPS.iter()
            .enumerate()
            .filter(|(_, (name, title, group, _, _))| {
                (self.include_missing || self.packages.contains_key(*name))
                    && (!self.selected_only || self.selected.contains(*name))
                    && self.group.is_none_or(|g| g == *group)
                    && (query.is_empty()
                        || fold(title).contains(&query)
                        || fold(name).contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn history_ui(&self, ui: &mut Ui, p: Palette) {
        let Some(log) = &self.log else { return };
        ui.colored_label(
            p.muted,
            format!(
                "{} işlem  ·  {} okunamayan kayıt  ·  En yeni üstte",
                log.records.len(),
                log.skipped
            ),
        );
        if log.records.is_empty() {
            ui.label("Henüz kaldırma kaydı yok.");
            return;
        }
        ui.colored_label(
            p.warn,
            "Store’dan yeniden yüklemek yerel verileri geri getirmeyebilir.",
        );
        let height = ui.available_height().max(260.);
        ScrollArea::vertical()
            .id_salt("debloat-history")
            .max_height(height)
            .show(ui, |ui| {
                for row in &log.records {
                    p.card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold(&row.title, 16.));
                            ui.colored_label(p.accent, &row.status);
                            store(ui, &row.family);
                        });
                        let date = chrono::DateTime::parse_from_rfc3339(&row.time)
                            .map(|t| {
                                t.with_timezone(&chrono::Local)
                                    .format("%d.%m.%Y • %H:%M")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        ui.colored_label(
                            p.muted,
                            format!("{date}   ·   {}   ·   {}", row.profile, row.version),
                        );
                        if let Some(e) = &row.error {
                            ui.colored_label(p.warn, e);
                        }
                    });
                }
            });
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Vec<String>> {
        let mut request = None;
        ui.horizontal(|ui| {
            ui.label(bold(
                if self.history {
                    "Kaldırma geçmişi"
                } else {
                    "Debloat"
                },
                28.,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.message = None;
                    }
                    if p.button(
                        ui,
                        if self.history {
                            "Kataloğa dön"
                        } else {
                            "Kaldırma geçmişi"
                        },
                        false,
                    )
                    .clicked()
                    {
                        self.history = !self.history;
                        self.refresh = self.history || !self.loaded;
                        self.message = None;
                    }
                });
            });
        });
        if let Some(r) = &self.message {
            ScrollArea::vertical()
                .id_salt("debloat-result")
                .max_height(90.)
                .show(ui, |ui| {
                    match r {
                        Ok(s) => ui.colored_label(p.green, s.trim()),
                        Err(e) => ui.colored_label(p.warn, e.trim()),
                    };
                });
        }
        if self.refresh && !busy {
            self.refresh = false;
            if self.history {
                self.log = None;
                return Some(vec!["debloat".into(), "--history".into(), "--json".into()]);
            }
            self.loaded = false;
            self.selected.clear();
            self.packages.clear();
            self.source = None;
            self.selected_only = false;
            return Some(vec!["debloat".into(), "--json".into()]);
        }
        if self.history {
            self.history_ui(ui, p);
            return None;
        }
        if !self.loaded {
            if busy {
                ui.spinner();
                ui.label("Bu hesabın uygulamaları taranıyor…");
            }
            return None;
        }
        ui.add_enabled_ui(!busy, |ui| {
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold("Hazır profil", 16.));
                    ComboBox::from_id_salt("profile")
                        .width(215.)
                        .selected_text(PROFILES[self.profile].title)
                        .show_ui(ui, |ui| {
                            for (i, pr) in PROFILES.iter().enumerate() {
                                ui.selectable_value(&mut self.profile, i, pr.title);
                            }
                        });
                    let count = self.choices().len();
                    if ui
                        .add_enabled(count > 0, Button::new(format!("Seçimi değiştir ({count})")))
                        .clicked()
                    {
                        self.prepare();
                    }
                });
                ui.colored_label(p.muted, PROFILES[self.profile].description);
            });
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Uygulama veya paket ara")
                        .desired_width(205.),
                );
                ComboBox::from_id_salt("group")
                    .selected_text(self.group.unwrap_or("Tüm gruplar"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.group, None, "Tüm gruplar");
                        for group in APPS.iter().map(|a| a.2).collect::<BTreeSet<_>>() {
                            ui.selectable_value(&mut self.group, Some(group), group);
                        }
                    });
                ui.checkbox(&mut self.include_missing, "Kurulu olmayanlar dahil");
                ui.checkbox(&mut self.selected_only, "Yalnız seçilenler");
            });
            let visible = self.visible();
            let hidden = self.selected.len()
                - visible
                    .iter()
                    .filter(|&&i| self.selected.contains(APPS[i].0))
                    .count();
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    p.muted,
                    format!(
                        "{} tanımlı   ·   {} kurulu   ·   {} gösteriliyor",
                        APPS.len(),
                        self.packages.len(),
                        visible.len()
                    ),
                );
                if hidden > 0 {
                    ui.colored_label(p.warn, format!("{hidden} seçim filtre dışında"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(format!("{} seçili", self.selected.len()), 16.));
                ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                    if p.button(ui, "Kaldırmayı incele", true).clicked() {
                        request = self.request();
                    }
                    if p.button(ui, "Temizle", false).clicked() {
                        self.selected.clear();
                        self.source = None;
                        self.selected_only = false;
                    }
                });
                ui.colored_label(p.muted, "Önizleme sonrasında onayınız istenir.");
            });
            if visible.is_empty() {
                ui.label("Filtreyle eşleşen uygulama yok.");
            }
            ScrollArea::vertical()
                .id_salt("debloat-list")
                .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 10.).max(220.))
                .show(ui, |ui| {
                    for i in visible {
                        let (name, title, group, effect, family) = APPS[i];
                        let mut checked = self.selected.contains(name);
                        let enabled = self.allowed(name);
                        p.card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        enabled,
                                        Checkbox::new(&mut checked, bold(title, 16.)),
                                    )
                                    .changed()
                                {
                                    if checked {
                                        self.selected.insert(name);
                                    } else {
                                        self.selected.remove(name);
                                    }
                                }
                                ui.colored_label(p.muted, group);
                                match self.packages.get(name) {
                                    None => ui.colored_label(p.muted, "Kurulu değil"),
                                    Some(pkg) if enabled => ui.colored_label(p.green, &pkg.version),
                                    Some(_) => {
                                        ui.colored_label(p.warn, "Korumalı veya kullanılamıyor")
                                    }
                                };
                                store(ui, family);
                            });
                            ui.colored_label(p.muted, name);
                            ui.label(effect);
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
    #[test]
    fn edited_profile_sends_only_checked_packages_even_when_filtered() {
        let mut screen = Debloat::default();
        let args = ["debloat".into(), "--json".into()];
        let list: Vec<_> = PROFILES[0]
            .names
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, n)| Package {
                name: n.to_string(),
                version: "1".into(),
                removable: i != 2,
            })
            .collect();
        screen.receive(&args, false, Ok(serde_json::to_string(&list).unwrap()));
        screen.prepare();
        assert_eq!(screen.selected.len(), 2);
        screen.selected.remove(PROFILES[0].names[1]);
        screen.search = "no results".into();
        assert!(screen.visible().is_empty());
        let req = screen.request().unwrap();
        assert_eq!(req[2], PROFILES[0].names[0]);
        assert_eq!(req.last().unwrap(), "light");
        let dry = super::super::desktop::preview(&req).unwrap();
        assert!(dry.contains(&"--dry-run".to_string()));
        assert!(!dry.contains(&"--yes".to_string()));
        screen.selected.insert(PROFILES[0].names[2]);
        assert!(screen.request().is_none());
    }
    #[test]
    fn failed_scan_cannot_reuse_selection() {
        let mut screen = Debloat {
            loaded: true,
            ..Default::default()
        };
        screen.receive(
            &["debloat".into(), "--json".into()],
            false,
            Err("scan failed".into()),
        );
        assert!(!screen.loaded);
        assert!(screen.request().is_none());
    }
}
