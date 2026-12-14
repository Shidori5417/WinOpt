use crate::{cleanup_report::*, panels::fold, theme::*};
use eframe::egui::*;
use std::collections::BTreeSet;
pub const MAX_SUGGESTED: usize = 100;
pub fn suggest(files: &[Candidate], shown: &[usize], now: i64) -> Vec<usize> {
    let mut items: Vec<_> = shown
        .iter()
        .copied()
        .filter(|&i| {
            let f = &files[i];
            f.enabled
                && f.group == "Geçici dosyalar"
                && f.modified < now - 30 * 86400
                && f.bytes >= 1 << 20
                && std::path::Path::new(&f.path)
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("tmp"))
        })
        .collect();
    items.sort_unstable_by_key(|&i| (std::cmp::Reverse(files[i].bytes), files[i].modified, i));
    items.truncate(MAX_SUGGESTED);
    items
}
#[derive(Default)]
pub struct Cleanup {
    pub refresh: bool,
    age: usize,
    browsers: bool,
    group: String,
    search: String,
    report: Report,
    groups: BTreeSet<String>,
    visible: Vec<usize>,
    recommended: Vec<usize>,
    selected: BTreeSet<usize>,
    total: u64,
    bytes: u64,
    ready: bool,
    message: Option<Result<String, String>>,
}
impl Cleanup {
    fn days(&self) -> u32 {
        [14, 7, 30][self.age]
    }
    fn reset_selection(&mut self) {
        self.selected.clear();
        self.bytes = 0;
    }
    fn filter(&mut self) {
        self.reset_selection();
        let query = fold(self.search.trim());
        self.visible = self
            .report
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                (self.group.is_empty() || self.group == f.group)
                    && (query.is_empty() || fold(&f.path).contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        self.total = self
            .visible
            .iter()
            .map(|&i| self.report.files[i].bytes)
            .sum();
        self.recommended = suggest(
            &self.report.files,
            &self.visible,
            chrono::Utc::now().timestamp(),
        );
    }
    fn select(&mut self, advice: bool) {
        self.selected = if advice {
            &self.recommended
        } else {
            &self.visible
        }
        .iter()
        .copied()
        .filter(|&i| self.report.files[i].enabled)
        .collect();
        self.bytes = self
            .selected
            .iter()
            .map(|&i| self.report.files[i].bytes)
            .sum();
    }
    fn request(&self) -> Option<Vec<String>> {
        if !self.ready || self.selected.is_empty() {
            return None;
        }
        let mut ids = Vec::new();
        let mut browser = false;
        for &i in &self.selected {
            let f = self.report.files.get(i)?;
            if !f.enabled || self.visible.binary_search(&i).is_err() {
                return None;
            }
            browser |= !matches!(
                f.group.as_str(),
                "Geçici dosyalar" | "Çökme dökümleri" | "DirectX önbelleği"
            );
            ids.push(f.id.as_str());
        }
        let mut args = vec![
            "storage".into(),
            "--clean".into(),
            "--days".into(),
            self.days().to_string(),
        ];
        if browser {
            if !self.browsers {
                return None;
            }
            args.push("--browsers".into());
        }
        args.extend(["--only".into(), ids.join(","), "--yes".into()]);
        Some(args)
    }
    pub fn receive(&mut self, args: &[String], write: bool, result: Result<String, String>) {
        if args.iter().any(|a| a == "--json") {
            self.ready = false;
            match result.and_then(|s| {
                serde_json::from_str::<Report>(&s)
                    .map_err(|e| format!("Tarama sonucu okunamadı. {e}"))
            }) {
                Ok(report) => {
                    self.report = report;
                    self.groups = self.report.files.iter().map(|f| f.group.clone()).collect();
                    if !self.groups.contains(&self.group) {
                        self.group.clear();
                    }
                    self.filter();
                    self.ready = true;
                }
                Err(e) => self.message = Some(Err(e)),
            }
        } else if write || args.iter().any(|s| s == "--history") || result.is_err() {
            self.message = Some(result);
            if write {
                self.refresh = true;
            }
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Vec<String>> {
        let mut request = None;
        ui.horizontal(|ui| {
            ui.label(bold("Disk temizliği", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.message = None;
                    }
                    if p.button(ui, "Geçmiş", false).clicked() {
                        request = Some(vec!["storage".into(), "--history".into()]);
                    }
                });
            });
        });
        if let Some(msg) = &self.message {
            ScrollArea::vertical()
                .id_salt("cleanup-result")
                .max_height(100.)
                .show(ui, |ui| {
                    match msg {
                        Ok(s) => ui.label(s.trim()),
                        Err(e) => ui.colored_label(p.warn, e.trim()),
                    };
                });
            if ui.link("Sonucu kapat").clicked() {
                self.message = None;
            }
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Şu süreden eski");
                for i in [1, 0, 2] {
                    if ui
                        .selectable_value(&mut self.age, i, format!("{} gün", [14, 7, 30][i]))
                        .changed()
                    {
                        self.refresh = true;
                    }
                }
                if ui
                    .checkbox(&mut self.browsers, "Tarayıcı önbelleklerini tara")
                    .changed()
                {
                    self.refresh = true;
                }
            });
        });
        if self.refresh && !busy {
            self.refresh = false;
            self.ready = false;
            self.report = Report::default();
            self.reset_selection();
            let mut args = vec![
                "storage".into(),
                "--json".into(),
                "--days".into(),
                self.days().to_string(),
            ];
            if self.browsers {
                args.push("--browsers".into());
            }
            return Some(args);
        }
        if !self.ready {
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Dosya kimlikleri ve disk alanı denetleniyor…");
                });
            }
            return request;
        }
        for v in &self.report.volumes {
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold(&v.root, 16.));
                    ui.colored_label(
                        p.muted,
                        format!("{} boş  /  {}", size(v.free), size(v.total)),
                    );
                    let ratio = v.total.saturating_sub(v.free) as f32 / v.total.max(1) as f32;
                    ui.add(
                        ProgressBar::new(ratio)
                            .desired_width(ui.available_width())
                            .text(format!("%{:.0} dolu", ratio * 100.)),
                    );
                });
            });
        }
        if !self.report.active.is_empty() {
            ui.colored_label(
                p.warn,
                format!(
                    "Açık tarayıcıların dosyaları korunuyor • {}",
                    self.report.active.join(", ")
                ),
            );
        }
        ui.add_enabled_ui(!busy, |ui| self.list(ui, p, &mut request));
        request
    }
    fn list(&mut self, ui: &mut Ui, p: Palette, request: &mut Option<Vec<String>>) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("cleanup-category")
                .width(175.)
                .selected_text(if self.group.is_empty() {
                    "Tüm kategoriler"
                } else {
                    &self.group
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(&mut self.group, String::new(), "Tüm kategoriler")
                        .changed();
                    for group in &self.groups {
                        changed |= ui
                            .selectable_value(&mut self.group, group.clone(), group)
                            .changed();
                    }
                });
            changed |= ui
                .add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Dosya veya klasör ara")
                        .desired_width(175.)
                        .margin(7),
                )
                .changed();
        });
        if changed {
            self.filter();
        }
        ui.colored_label(
            p.muted,
            format!(
                "{} / {} dosya   ·   {}   ·   {} öğe atlandı",
                self.visible.len(),
                self.report.files.len(),
                size(self.total),
                self.report.skipped
            ),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.recommended.is_empty(),
                    Button::new(format!("Önerilenleri seç ({})", self.recommended.len())),
                )
                .clicked()
            {
                self.select(true);
            }
            if ui
                .add_enabled(!self.visible.is_empty(), Button::new("Filtredekileri seç"))
                .clicked()
            {
                self.select(false);
            }
            if ui
                .add_enabled(!self.selected.is_empty(), Button::new("Seçimi temizle"))
                .clicked()
            {
                self.reset_selection();
            }
            ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                if p.button(
                    ui,
                    &format!(
                        "Önizle  ·  {} dosya  ·  {}",
                        self.selected.len(),
                        size(self.bytes)
                    ),
                    true,
                )
                .clicked()
                {
                    *request = self.request();
                }
            });
        });
        ui.colored_label(p.muted,"Öneri ölçütü • Geçici klasöründeki 30 günden eski, en az 1 MiB boyutlu en büyük 100 .tmp dosyası.");
        if self.visible.is_empty() {
            ui.label("Bu ölçütlere uyan dosya yok.");
            return;
        }
        let mut scroll = ScrollArea::vertical()
            .id_salt("cleanup-candidates")
            .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 8.).max(170.));
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 64., self.visible.len(), |ui, range| {
            for &i in &self.visible[range] {
                let f = &self.report.files[i];
                ui.push_id(i, |ui| {
                    let mut selected = self.selected.contains(&i);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(f.enabled, Checkbox::without_text(&mut selected))
                            .changed()
                        {
                            if selected {
                                self.selected.insert(i);
                                self.bytes += f.bytes;
                            } else {
                                self.selected.remove(&i);
                                self.bytes -= f.bytes;
                            }
                        }
                        ui.label(bold(size(f.bytes), 15.));
                        ui.colored_label(p.accent, &f.group);
                        if let Some(time) = chrono::DateTime::from_timestamp(f.modified, 0) {
                            ui.colored_label(
                                p.muted,
                                time.with_timezone(&chrono::Local)
                                    .format("%d.%m.%Y %H:%M")
                                    .to_string(),
                            );
                        }
                        if !f.enabled {
                            ui.colored_label(p.warn, "Salt okunur");
                        }
                    });
                    let path = std::path::Path::new(&f.path);
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(&f.path);
                    ui.horizontal(|ui| {
                        ui.add(Label::new(bold(name, 14.)).truncate())
                            .on_hover_text(&f.path);
                        if let Some(parent) = path.parent() {
                            ui.add(
                                Label::new(RichText::new(parent.to_string_lossy()).color(p.muted))
                                    .truncate(),
                            )
                            .on_hover_text(&f.path);
                        }
                    });
                    ui.separator();
                });
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn file(n: usize) -> Candidate {
        Candidate {
            id: format!("{n:024x}"),
            path: format!("sample{n}.TMP"),
            group: "Geçici dosyalar".into(),
            bytes: (1 << 20) + n as u64,
            modified: 0,
            enabled: true,
        }
    }
    #[test]
    fn advice_obeys_cutoff_type_size_and_limit() {
        let mut files: Vec<_> = (0..107).map(file).collect();
        files[106].enabled = false;
        files[105].group = "DirectX önbelleği".into();
        files[104].path = "other.txt".into();
        files[103].modified = 86400;
        files[102].bytes = (1 << 20) - 1;
        let indices: Vec<_> = (0..files.len()).collect();
        assert_eq!(
            suggest(&files, &indices, 31 * 86400),
            (2..=101).rev().collect::<Vec<_>>()
        );
        assert_eq!(suggest(&files, &[0, 102, 103], 31 * 86400), [0]);
    }
    #[test]
    fn selection_is_explicit_and_never_survives_filter_change() {
        let mut view = Cleanup {
            ready: true,
            ..Default::default()
        };
        view.report.files = vec![file(1), file(2)];
        view.report.files[0].enabled = false;
        view.filter();
        assert!(view.request().is_none());
        view.select(false);
        assert_eq!(view.selected, BTreeSet::from([1]));
        let request = view.request().unwrap();
        assert!(request.contains(&view.report.files[1].id));
        let dry = crate::desktop::preview(&request).unwrap();
        assert!(!dry.contains(&"--yes".to_string()));
        assert!(dry.ends_with(&["--snapshot".into(), "new".into()]));
        view.search = "sample1".into();
        view.filter();
        assert!(view.request().is_none());
        assert_eq!(view.bytes, 0);
    }
}
