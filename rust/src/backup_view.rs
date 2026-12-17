use crate::{
    backup_report::{Comparison, List},
    panels::pick,
    theme::*,
};
use eframe::egui::*;

#[derive(Default)]
pub struct Backups {
    pub refresh: bool,
    list: List,
    diff: Option<(String, Comparison)>,
    result: Option<Result<String, String>>,
    error: Option<String>,
}
pub enum Action {
    Run(Vec<String>, bool),
    Review(Vec<String>, String),
    Open(usize),
}
fn date(time: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(time)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y  •  %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| time.into())
}
fn setting_name(key: &str) -> &str {
    match key.rsplit('\\').next().unwrap_or(key) {
        "AppsUseLightTheme" => "Uygulama teması",
        "SystemUsesLightTheme" => "Windows teması",
        "TaskbarAl" => "Görev çubuğu hizalaması",
        "EnableTransparency" => "Saydamlık efektleri",
        "HideFileExt" => "Dosya uzantılarını gizle",
        "ShowTaskViewButton" => "Görev görünümü düğmesi",
        "TaskbarDa" => "Pencere öğeleri",
        name => name,
    }
}
fn compare(path: String) -> Action {
    Action::Run(
        vec!["profiles".into(), "diff".into(), path, "--json".into()],
        false,
    )
}
fn review(path: &str, diff: &Comparison) -> Option<Action> {
    if diff.changes.is_empty() {
        return None;
    }
    let mut text = format!(
        "{} tarihli yedekten {} ayar geri yüklenecek. Önce mevcut ayarlar otomatik yedeklenecek.",
        date(&diff.time),
        diff.changes.len()
    );
    for notice in &diff.notices {
        text.push('\n');
        text.push_str(notice);
    }
    for change in &diff.changes {
        text.push_str(&format!(
            "\n\n{}\n{} → {}",
            change.key, change.current, change.target
        ));
    }
    Some(Action::Review(
        vec![
            "profiles".into(),
            "restore".into(),
            path.into(),
            "--expected".into(),
            diff.digest.clone(),
            "--yes".into(),
        ],
        text,
    ))
}
impl Backups {
    pub fn request(&mut self) -> Vec<String> {
        self.refresh = false;
        self.diff = None;
        self.error = None;
        self.list = List::default();
        #[cfg(feature = "image")]
        if std::env::var_os("WINOPT_VISUAL_TEST").is_some()
            && let Ok(file) = std::env::var("WINOPT_TEST_DIFF")
        {
            return vec!["profiles".into(), "diff".into(), file, "--json".into()];
        }
        vec!["profiles".into(), "backups".into(), "--json".into()]
    }
    pub fn receive(&mut self, args: &[String], r: Result<String, String>) {
        self.diff = None;
        self.error = None;
        match args.get(1).map(String::as_str) {
            Some("backups") => {
                match r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
                    Ok(list) => self.list = list,
                    Err(e) => self.error = Some(e),
                }
            }
            Some("diff") => {
                match r.and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
                    Ok(diff) => {
                        self.diff = Some((args.get(2).cloned().unwrap_or_default(), diff));
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            _ => {
                self.result = Some(r);
                self.refresh = true
            }
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(bold("Ayar yedekleri", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yedek oluştur", true).clicked() {
                        action = Some(Action::Run(vec!["profiles".into(), "backup".into()], true))
                    }
                    if p.button(ui, "Dosya aç", false).clicked()
                        && let Some(file) = pick(false)
                    {
                        action = Some(compare(file))
                    }
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                        self.result = None
                    }
                });
            });
        });
        ui.colored_label(
            p.muted,
            "Katalogdaki kullanıcı ayarlarını kaydedin veya bir JSON yedeğiyle karşılaştırın.",
        );
        if let Some(r) = &self.result {
            match r {
                Ok(s) => {
                    ui.colored_label(p.green, "İşlem tamamlandı.");
                    ui.collapsing("Sonuç ve dosya konumu", |ui| {
                        ui.label(s);
                    });
                }
                Err(e) => {
                    ui.colored_label(p.warn, e);
                }
            }
        }
        if let Some(e) = &self.error {
            ui.colored_label(p.warn, e);
        }
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("İşlem sürüyor…");
            });
        }
        if let Some((file, diff)) = &self.diff {
            let mut close = false;
            p.card().inner_margin(15).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold("Karşılaştırma", 19.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Listeye dön").clicked() {
                            close = true;
                        }
                    });
                });
                let filename = std::path::Path::new(file)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or(file);
                ui.add(Label::new(RichText::new(filename).color(p.muted)).truncate())
                    .on_hover_text(file);
                ui.horizontal_wrapped(|ui| {
                    ui.label(date(&diff.time));
                    ui.colored_label(p.accent, format!("{} ayar", diff.total));
                    ui.colored_label(
                        p.green,
                        format!("{} aynı", diff.total.saturating_sub(diff.changes.len())),
                    );
                    if !diff.changes.is_empty() {
                        ui.colored_label(p.warn, format!("{} farklı", diff.changes.len()));
                    }
                });
                if diff.changes.is_empty() {
                    ui.colored_label(p.green, "Yedekteki tüm değerler mevcut ayarlarla aynı.");
                } else {
                    for notice in &diff.notices {
                        ui.colored_label(p.warn, notice);
                    }
                    ui.separator();
                    ui.columns(2, |c| {
                        c[0].label(bold("Mevcut değer", 14.).color(p.muted));
                        c[1].label(bold("Yedekteki değer", 14.).color(p.accent));
                    });
                    ScrollArea::vertical()
                        .id_salt(("settings", file))
                        .max_height((ui.clip_rect().height() - 320.).clamp(170., 340.))
                        .show(ui, |ui| {
                            for change in &diff.changes {
                                ui.separator();
                                ui.label(bold(setting_name(&change.key), 15.))
                                    .on_hover_text(&change.key);
                                ui.add(
                                    Label::new(RichText::new(&change.key).small().color(p.muted))
                                        .truncate(),
                                )
                                .on_hover_text(&change.key);
                                ui.columns(2, |c| {
                                    c[0].label(&change.current);
                                    c[1].colored_label(p.accent, &change.target);
                                });
                            }
                        });
                }
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if !diff.changes.is_empty()
                            && p.button(ui, "Geri yüklemeyi incele", true).clicked()
                        {
                            action = review(file, diff)
                        }
                        if p.button(ui, "Tekrar karşılaştır", false).clicked() {
                            action = Some(compare(file.clone()))
                        }
                    });
                });
            });
            if close {
                self.diff = None;
            }
        } else if !self.refresh {
            p.card().inner_margin(16).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold(
                    format!("Kayıtlı yedekler  ({})", self.list.items.len()),
                    18.,
                ));
                if self.list.skipped > 0 {
                    ui.colored_label(p.warn, format!("{} dosya okunamadı.", self.list.skipped));
                }
                if self.list.items.is_empty() && !busy && self.error.is_none() {
                    ui.add_space(12.);
                    ui.label("Henüz bir yedek oluşturmadınız.");
                    ui.colored_label(p.muted, "İlk yedeğinizi oluşturduğunuzda burada görünecek.");
                    ui.add_space(12.);
                }
                ScrollArea::vertical()
                    .id_salt("backup-list")
                    .max_height(340.)
                    .show_rows(ui, 46., self.list.items.len(), |ui, range| {
                        for i in range {
                            let item = &self.list.items[i];
                            ui.horizontal(|ui| {
                                ui.set_height(46.);
                                ui.label(bold(date(&item.time), 15.))
                                    .on_hover_text(&item.path);
                                ui.colored_label(
                                    p.muted,
                                    format!("{} kullanıcı ayarı", item.count),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled(!busy, Button::new("Karşılaştır"))
                                        .on_hover_text(&item.path)
                                        .clicked()
                                    {
                                        action = Some(compare(item.path.clone()))
                                    }
                                });
                            });
                        }
                    });
            });
        }
        ui.add_space(5.);
        ui.label(bold("Kurtarma seçenekleri", 16.));
        ui.colored_label(p.muted,"Geri yükleme öncesinde mevcut ayarlar ayrıca yedeklenir. Kişisel dosyalar ve uygulamalar bu yedeklere dahil değildir.");
        ui.horizontal_wrapped(|ui| {
            if ui.link("Değişiklikleri geri al").clicked() {
                action = Some(Action::Open(24))
            }
            if ui.link("Windows sistem kurtarma").clicked() {
                action = Some(Action::Open(30))
            }
        });
        if matches!(action, Some(Action::Run(..))) {
            self.result = None;
            self.error = None;
            self.diff = None;
        }
        action
    }
}
