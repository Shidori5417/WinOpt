//! Native journal browser. Confirmation is bound to the exact reviewed record.
use crate::{
    journal_report::{Item, Report},
    panels::{fold, pick},
    theme::*,
};
use eframe::egui::*;

#[derive(Default)]
pub struct Journals {
    pub refresh: bool,
    single: Option<String>,
    list: Report,
    query: String,
    index: usize,
    errors: Option<String>,
    result: Option<Result<String, String>>,
}
pub struct Review {
    pub args: Vec<String>,
    pub preview: String,
}

fn name(item: &Item) -> &str {
    match item.label.as_str() {
        "ag" => "Ağ ayarları",
        "gizlilik" => "Gizlilik",
        "kisisellestirme" => "Kişiselleştirme",
        "gaming" => "Oyun ayarları",
        "guc" => "Güç yönetimi",
        "performans" => "Performans",
        "" => "Ayar kaydı",
        other => other,
    }
}
fn date(item: &Item) -> String {
    chrono::DateTime::parse_from_rfc3339(&item.created)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y  •  %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| item.created.clone())
}
fn review(item: &Item, admin: bool) -> Review {
    let mut preview = format!(
        "{}  •  {}\n{} adım incelendi. Geri alınamayan adımlar kayıtta korunur.",
        name(item),
        date(item),
        item.count
    );
    if item.admin && !admin {
        preview.push_str("\nYönetici yetkisi gerektiren adımlar geri alınamayabilir. Bu adımlar kayıtta tutulur.");
    }
    if item.unverified > 0 {
        preview.push_str(&format!("\n{} adımın ilk uygulaması doğrulanamadı. Geri alma öncesinde mevcut değerler yeniden denetlenir.",item.unverified));
    }
    for group in &item.groups {
        preview.push_str(&format!("\n• {}  ({} adım)", group.title, group.count));
    }
    Review {
        args: vec![
            "revert".into(),
            "--journal".into(),
            item.path.clone(),
            "--expected".into(),
            item.digest.clone(),
            "--yes".into(),
        ],
        preview,
    }
}
impl Journals {
    pub fn checked(&mut self, result: Result<String, String>) {
        self.errors = result.err();
        self.result = None;
    }
    pub fn request(&mut self) -> Vec<String> {
        self.refresh = false;
        self.errors = None;
        self.list = Report::default();
        let mut args = vec!["journals".into(), "--json".into()];
        if let Some(path) = &self.single {
            args.extend(["--journal".into(), path.clone()]);
        }
        args
    }
    pub fn receive(&mut self, write: bool, r: Result<String, String>) {
        if write {
            if r.is_ok() {
                self.single = None;
            }
            self.result = Some(r);
            self.list = Report::default();
            self.refresh = true;
            return;
        }
        match r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
            Ok(data) => self.list = data,
            Err(e) => self.errors = Some(e),
        }
    }
    pub fn load(&mut self, path: Option<String>) {
        self.single = path;
        self.index = 0;
        self.query.clear();
        self.refresh = true;
        self.result = None;
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, admin: bool, busy: bool) -> Option<Review> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(bold("Geri alma", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(
                        ui,
                        if self.single.is_some() {
                            "Tüm kayıtlar"
                        } else {
                            "Yenile"
                        },
                        true,
                    )
                    .clicked()
                    {
                        self.load(None);
                    }
                    if p.button(ui, "Dosya aç", false).clicked()
                        && let Some(path) = pick(false)
                    {
                        self.load(Some(path));
                    }
                });
            });
        });
        if let Some(result) = &self.result {
            match result {
                Ok(s) => {
                    ui.colored_label(p.green, "Geri alma tamamlandı. Kayıt arşivlendi.");
                    ui.collapsing("İşlem ayrıntıları", |ui| {
                        ui.label(s);
                    });
                }
                Err(e) => {
                    ui.colored_label(
                        p.warn,
                        "Geri alma tamamlanamadı. Kalan adımlar için güncel kaydı inceleyin.",
                    );
                    ui.label(e);
                }
            }
        }
        if let Some(e) = &self.errors {
            ui.colored_label(p.warn, e);
        }
        if self.refresh || busy && self.list.directory.is_empty() {
            ui.spinner();
            return None;
        }
        if !self.list.directory.is_empty() {
            ui.add(Label::new(RichText::new(&self.list.directory).color(p.muted)).truncate())
                .on_hover_text(&self.list.directory);
        }
        if !self.list.errors.is_empty() {
            ui.collapsing(
                RichText::new(format!("{} kayıt okunamadı", self.list.errors.len())).color(p.warn),
                |ui| {
                    for e in &self.list.errors {
                        ui.label(e);
                    }
                },
            );
        }
        if self.list.items.is_empty() {
            if self.errors.is_none() && self.list.errors.is_empty() {
                ui.label("Geri alınabilecek etkin kayıt yok.");
            }
            return None;
        }
        ui.add_space(4.);
        ui.horizontal(|ui| {
            if ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Kayıt, ayar veya tarih ara")
                        .desired_width((ui.available_width() - 260.).max(180.)),
                )
                .changed()
            {
                self.index = 0
            }
            if ui.small_button("Temizle").clicked() {
                self.query.clear();
                self.index = 0;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    bold(format!("{} etkin kayıt", self.list.items.len()), 14.).color(p.accent),
                );
            });
        });
        let q = fold(self.query.trim());
        let matches: Vec<_> = self
            .list
            .items
            .iter()
            .filter(|item| {
                q.is_empty()
                    || fold(name(item)).contains(&q)
                    || fold(&item.label).contains(&q)
                    || date(item).contains(&q)
                    || item
                        .groups
                        .iter()
                        .any(|g| fold(&g.title).contains(&q) || fold(&g.id).contains(&q))
            })
            .collect();
        let pages = matches.len().div_ceil(4);
        self.index = self.index.min(pages.saturating_sub(1));
        if pages == 0 {
            ui.label("Aramanızla eşleşen kayıt yok.");
            return None;
        }
        if pages > 1 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} sonuç", matches.len())).color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(self.index + 1 < pages, Button::new("Sonraki"))
                        .clicked()
                    {
                        self.index += 1
                    }
                    ui.label(format!("{} / {pages}", self.index + 1));
                    if ui
                        .add_enabled(self.index > 0, Button::new("Önceki"))
                        .clicked()
                    {
                        self.index -= 1
                    }
                });
            });
        }
        for item in matches.into_iter().skip(self.index * 4).take(4) {
            ui.push_id(&item.path, |ui| {
                p.card().inner_margin(13).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let w = ui.available_width();
                        ui.allocate_ui_with_layout(
                            vec2(w - 150., 25.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(w - 150.);
                                ui.add(Label::new(bold(name(item), 17.)).truncate())
                                    .on_hover_text(&item.path);
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !busy,
                                    Button::new(if item.count == 0 {
                                        "Arşivle"
                                    } else {
                                        "İncele ve geri al"
                                    }),
                                )
                                .clicked()
                            {
                                action = Some(review(item, admin));
                            }
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(p.muted, date(item));
                        ui.colored_label(p.accent, format!("{} değişiklik", item.count));
                        ui.colored_label(p.muted, format!("Windows {}", item.build));
                        if item.admin {
                            ui.colored_label(if admin { p.muted } else { p.warn }, "Yönetici");
                        }
                        if item.completed > 0 {
                            ui.colored_label(
                                p.green,
                                format!("{} adım geri alındı", item.completed),
                            );
                        }
                        if item.unverified>0{
                            ui.colored_label(p.warn,format!("{} adım doğrulanamadı",item.unverified)).on_hover_text("İşlem yarıda kalmış olabilir. İncele ve geri al ile güncel durumu denetleyin.");
                        }
                    });
                    let summary = item
                        .groups
                        .iter()
                        .take(3)
                        .map(|g| g.title.as_str())
                        .collect::<Vec<_>>()
                        .join("  •  ");
                    if !summary.is_empty() {
                        ui.add(Label::new(summary).truncate())
                            .on_hover_text("Tüm adımlar için ayrıntıları açın.");
                    }
                    ui.collapsing(format!("Ayrıntılar  ({})", item.groups.len()), |ui| {
                        for g in &item.groups {
                            ui.label(format!("• {}  ({} adım)", g.title, g.count))
                                .on_hover_text(&g.id);
                        }
                        ui.small(&item.path);
                    });
                });
            });
        }
        action
    }
}
