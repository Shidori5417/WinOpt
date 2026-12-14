use crate::{library::Library, panels::fold, theme::*};
use eframe::egui::*;
#[derive(Default)]
pub struct Games {
    pub refresh: bool,
    data: Library,
    selected: Option<usize>,
    query: String,
    filtered: Option<(String, bool, Vec<usize>, usize)>,
    saved: bool,
    manual: Option<(String, String)>,
    report: Option<Result<String, String>>,
}
pub enum Action {
    Read(Vec<String>),
    Write(String, Vec<String>),
    Page(usize),
}
fn read(flag: &str) -> Action {
    Action::Read(vec!["games".into(), flag.into()])
}
fn write(label: &str, parts: &[&str]) -> Action {
    let mut args = vec!["games".into()];
    args.extend(parts.iter().map(|s| s.to_string()));
    args.push("--yes".into());
    Action::Write(label.into(), args)
}
impl Games {
    #[cfg(feature = "image")]
    pub fn sample(&mut self) {
        self.data.rows = [
            ("Gökyüzü", "Steam"),
            ("Ufuk", "Epic Games"),
            ("Kuzey Yolu", "Xbox"),
        ]
        .into_iter()
        .map(|(title, store)| crate::library::Row {
            title: title.into(),
            store: store.into(),
            folder: format!(r"C:\Oyunlar\{title}"),
            exe: Some(format!(r"C:\Oyunlar\{title}\Game.exe")),
            profile: (store == "Steam").then(|| "competitive".into()),
            gpu: Some(2),
        })
        .collect();
        self.selected = Some(0);
    }
    pub fn scan(&self) -> Vec<String> {
        let mut args = vec!["games".into(), "--json".into()];
        if let Some((exe, title)) = &self.manual {
            args.extend(["--manual".into(), exe.clone(), title.clone()]);
        }
        args
    }
    fn pick(&mut self, title: Option<String>) {
        if let Some(exe) = crate::panels::pick_exe() {
            let name = title.unwrap_or_else(|| {
                std::path::Path::new(&exe)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
            self.manual = Some((exe, name));
            self.selected = None;
            self.query.clear();
            self.saved = false;
            self.refresh = true;
            self.report = None;
        }
    }
    pub fn receive(&mut self, args: &[String], result: Result<String, String>) {
        match args.get(1).map(String::as_str) {
            Some("--json") => {
                let old = self
                    .selected
                    .and_then(|i| self.data.rows.get(i))
                    .and_then(|r| r.exe.clone())
                    .or_else(|| self.manual.as_ref().map(|m| m.0.clone()));
                self.selected = None;
                match result.and_then(|s| {
                    serde_json::from_str::<Library>(&s)
                        .map_err(|e| format!("Kitaplık okunamadı • {e}"))
                }) {
                    Ok(data) => {
                        self.data = data;
                        self.filtered = None;
                        if let Some(exe) = old {
                            let key = exe.to_lowercase();
                            self.selected = self.data.rows.iter().position(|r| {
                                r.exe.as_ref().is_some_and(|e| e.to_lowercase() == key)
                            });
                        }
                        if self.report.as_ref().is_some_and(Result::is_err) {
                            self.report = None;
                        }
                    }
                    Err(e) => {
                        self.manual = None;
                        self.report = Some(Err(e));
                    }
                }
            }
            flag => {
                if result.is_ok()
                    && matches!(flag, Some("--gpu" | "--save" | "--forget"))
                    && args.last().is_some_and(|a| a == "--yes")
                {
                    self.refresh = true;
                    if flag == Some("--save") {
                        self.manual = None;
                    }
                }
                self.report = Some(result);
            }
        }
    }
    fn visible(&self) -> Vec<usize> {
        let q = fold(self.query.trim());
        self.data
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (!self.saved || r.profile.is_some())
                    && (q.is_empty()
                        || fold(&r.title).contains(&q)
                        || fold(&r.store).contains(&q)
                        || r.exe.as_ref().is_some_and(|p| fold(p).contains(&q)))
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Action> {
        let mut act = None;
        ui.add_enabled_ui(!busy, |ui| {
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.query)
                            .hint_text("Oyun, mağaza veya dosya ara")
                            .desired_width(230.),
                    );
                    ui.checkbox(&mut self.saved, "Profil kayıtlı");
                    if p.button(ui, "Yenile", false).clicked() {
                        self.refresh = true;
                    }
                    if p.button(ui, "Oyun ekle", true).clicked() {
                        self.pick(None);
                    }
                });
                if let Some(e) = &self.data.warning {
                    ui.colored_label(p.warn, e);
                }
                if self
                    .filtered
                    .as_ref()
                    .is_none_or(|(query, saved, ..)| query != &self.query || *saved != self.saved)
                {
                    let rows = self.visible();
                    let count = rows
                        .iter()
                        .filter(|&&i| self.data.rows[i].profile.is_some())
                        .count();
                    self.filtered = Some((self.query.clone(), self.saved, rows, count));
                }
                let Some((_, _, rows, count)) = &self.filtered else {
                    return;
                };
                if self.selected.is_some_and(|i| !rows.contains(&i)) {
                    self.selected = None;
                }
                if rows.is_empty() {
                    ui.colored_label(
                        p.muted,
                        if busy && self.data.rows.is_empty() {
                            "Kitaplık okunuyor…"
                        } else if self.data.rows.is_empty() {
                            "Oyun bulunamadı. Oyun ekle ile bir .exe dosyası seçin."
                        } else {
                            "Filtreyle eşleşen oyun yok."
                        },
                    );
                } else {
                    ui.colored_label(
                        p.muted,
                        format!("{} oyun  ·  {} kayıtlı profil", rows.len(), count),
                    );
                    ScrollArea::vertical()
                        .id_salt("game-rows")
                        .max_height(164.)
                        .show_rows(ui, 32., rows.len(), |ui, range| {
                            for n in range {
                                let i = rows[n];
                                let r = &self.data.rows[i];
                                ui.push_id(i, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.set_height(32.);
                                        ui.add_sized(
                                            [96., 25.],
                                            Label::new(RichText::new(&r.store).color(p.muted))
                                                .truncate(),
                                        );
                                        let width = (ui.available_width() - 104.).max(90.);
                                        if ui
                                            .add_sized(
                                                [width, 28.],
                                                Button::selectable(
                                                    self.selected == Some(i),
                                                    &r.title,
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&r.folder)
                                            .clicked()
                                        {
                                            self.selected = Some(i);
                                            self.report = None;
                                        }
                                        if let Some(profile) = &r.profile {
                                            ui.colored_label(
                                                p.green,
                                                if profile == "competitive" {
                                                    "Rekabetçi"
                                                } else {
                                                    "Oyun"
                                                },
                                            );
                                        }
                                    });
                                });
                            }
                        });
                }
            });
            let mut pick = None;
            if let Some(row) = self.selected.and_then(|i| self.data.rows.get(i)) {
                p.card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(bold(&row.title, 17.));
                        if ui.link("Dosya seç").clicked() {
                            pick = Some(row.title.clone());
                        }
                    });
                    if let Some(exe) = row.exe.as_deref() {
                        ui.colored_label(p.muted, exe);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("GPU tercihi");
                            for (n, label) in
                                ["Windows seçsin", "Güç tasarrufu", "Yüksek performans"]
                                    .iter()
                                    .enumerate()
                            {
                                if ui.selectable_label(row.gpu == Some(n), *label).clicked()
                                    && row.gpu != Some(n)
                                {
                                    act = Some(write(label, &["--gpu", exe, &n.to_string()]));
                                }
                            }
                        });
                        if row.gpu.is_none() {
                            ui.colored_label(
                                p.warn,
                                "GPU tercihi okunamadı veya özel bir değer var.",
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Profil kaydet");
                            for (key, label) in [("gaming", "Oyun"), ("competitive", "Rekabetçi")]
                            {
                                if ui
                                    .selectable_label(row.profile.as_deref() == Some(key), label)
                                    .clicked()
                                    && row.profile.as_deref() != Some(key)
                                {
                                    act = Some(write(
                                        &format!("{label} profilini kaydet"),
                                        &["--save", exe, key, &row.title],
                                    ));
                                }
                            }
                            if row.profile.is_some() {
                                if p.button(ui, "İzlemeyi başlat", true).clicked() {
                                    act = Some(write("İzlemeyi başlat", &["--watch", exe]));
                                }
                                if ui.button("Profili kaldır").clicked() {
                                    act = Some(write("Profili kaldır", &["--forget", exe]));
                                }
                            }
                        });
                    } else {
                        ui.colored_label(p.muted, &row.folder);
                        ui.label("GPU ve profil ayarları için oyunun .exe dosyasını seçin.");
                    }
                });
            }
            if let Some(title) = pick {
                self.pick(Some(title));
            }
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("Oyun oturumu", 16.));
                ui.horizontal_wrapped(|ui| {
                    for (title, flag) in [
                        ("Durum", "--status"),
                        ("Uyumluluk", "--check"),
                        ("Yük ölç", "--load"),
                        ("İzlemeyi durdur", "--stop"),
                        ("Oturumu kurtar", "--recover"),
                    ] {
                        if ui.button(title).clicked() {
                            act = Some(if matches!(flag, "--stop" | "--recover") {
                                write(title, &[flag])
                            } else {
                                read(flag)
                            });
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, id) in [
                        ("Oyun ayarları", 4),
                        ("Kare süreleri", 18),
                        ("Test merkezi", 27),
                    ] {
                        if ui.link(name).clicked() {
                            act = Some(Action::Page(id));
                        }
                    }
                });
            });
        });
        if let Some(result) = &self.report {
            match result {
                Ok(s) => ui.label(s.trim()),
                Err(e) => ui.colored_label(p.warn, e.trim()),
            };
        }
        act
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_keeps_paths_as_arguments_and_filters_profiles() {
        let mut g = Games::default();
        let exe = r"C:\Oyunlar\A B.exe";
        g.manual = Some((exe.into(), "Şehir".into()));
        let data = Library {
            rows: vec![
                crate::library::Row {
                    title: "Şehir".into(),
                    exe: Some(exe.into()),
                    profile: Some("gaming".into()),
                    ..Default::default()
                },
                crate::library::Row {
                    title: "Başka".into(),
                    ..Default::default()
                },
            ],
            warning: None,
        };
        g.receive(&g.scan(), Ok(serde_json::to_string(&data).unwrap()));
        assert_eq!(g.selected, Some(0));
        g.saved = true;
        g.query = "ŞEHİR".into();
        assert_eq!(g.visible(), vec![0]);
        let Action::Write(_, args) = write("test", &["--gpu", exe, "2"]) else {
            panic!()
        };
        assert_eq!(args, ["games", "--gpu", exe, "2", "--yes"]);
        g.receive(&args, Ok("ok".into()));
        assert!(g.refresh);
    }
}
