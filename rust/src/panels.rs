use crate::{
    jobs::Report,
    pages::{PAGES, arguments},
    theme::*,
};
use eframe::egui::*;
use serde_json::Value;
use std::collections::BTreeSet;
#[derive(Default)]
pub struct Readings {
    first: Option<[f64; 3]>,
    last: Option<[f64; 3]>,
}
impl Readings {
    pub fn record(&mut self, raw: &str) -> Result<String, String> {
        let v: [f64; 3] = serde_json::from_str(raw).map_err(|_| "Ölçüm okunamadı.")?;
        if !(0.0..=100.).contains(&v[0]) || v[1] < 0. || v[1] > v[2] || v[2] <= 0. {
            return Err("Geçersiz ölçüm.".into());
        }
        if let Some(first) = self.first {
            self.last = Some(v);
            Ok(Self::difference(first, v))
        } else {
            self.first = Some(v);
            Ok("İlk ölçüm bu oturum için kaydedildi.".into())
        }
    }
    fn difference(first: [f64; 3], last: [f64; 3]) -> String {
        format!(
            "CPU {:+.1} puan    •    RAM {:+.0} MiB",
            last[0] - first[0],
            (last[1] - first[1]) * 1024.
        )
        .replace('.', ",")
    }
    pub fn show(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> bool {
        let mut run = false;
        ui.horizontal_wrapped(|ui| {
            run = ui
                .add_enabled(
                    !busy,
                    Button::new(if self.first.is_some() {
                        "Tekrar ölç"
                    } else {
                        "5 sn ölç"
                    }),
                )
                .on_hover_text("İşlemci ve bellek kullanımını aynı iş yükü altında karşılaştırın.")
                .clicked();
            if let Some(a) = self.first {
                for (name, v) in [("İlk", Some(a)), ("Son", self.last)] {
                    if let Some([cpu, ram, _]) = v {
                        ui.colored_label(
                            p.muted,
                            format!("{name}   CPU %{cpu:.1}   RAM {ram:.2} GiB").replace('.', ","),
                        );
                    }
                }
                if let Some(b) = self.last {
                    ui.strong(Self::difference(a, b));
                }
                if ui.add_enabled(!busy, Button::new("Sıfırla")).clicked() {
                    *self = Self::default();
                }
            }
        });
        run
    }
}
#[cfg(test)]
#[test]
fn preserves_initial_reading_on_failure_and_repeat() {
    let mut r = Readings::default();
    r.record("[13,8,16]").unwrap();
    r.record("[12,6,16]").unwrap();
    assert!(r.record("[27,17,16]").is_err());
    assert_eq!(
        r.record("[18,7,16]").unwrap(),
        "CPU +5,0 puan    •    RAM -1024 MiB"
    );
}
#[derive(Default)]
pub struct State {
    pub readings: Readings,
    pub title: String,
    pub map: Option<crate::disk_map::Map>,
    pub drill: Option<String>,
    pub input: String,
    pub query: String,
    pub result: Option<Report>,
    pub last: String,
    pub only: String,
    pub selected: BTreeSet<String>,
    pub days: usize,
    pub groups: [bool; 3],
    pub kind: usize,
    pub sort: usize,
    pub export: String,
    pub size: bool,
    pub preset: usize,
    pub restart: bool,
    pub skip_point: bool,
    pub chosen_only: bool,
    pub rounds: usize,
    pub no_ping: bool,
}
pub fn fold(s: &str) -> String {
    s.replace('İ', "i")
        .replace('I', "ı")
        .to_lowercase()
        .replace('ı', "i")
}
pub fn catalog(i: usize) -> Option<Value> {
    let name = match i {
        2 => "gizlilik",
        3 => "performans",
        4 => "gaming",
        5 => "guc",
        6 => "kisisellestirme",
        7 => "ag",
        10 => "apps/uygulamalar",
        _ => return None,
    };
    let rel = format!("catalogs/{name}.json");
    let path = std::env::current_exe()
        .ok()?
        .with_file_name("catalogs")
        .join(format!("{name}.json"));
    let bytes = if path.is_file() {
        std::fs::read(path).ok()?
    } else {
        let exe = std::env::current_exe().ok()?;
        let root = exe
            .ancestors()
            // Cargo's unit test executable is nested under build/<crate>/<hash>/out.
            .take(if cfg!(test) { 10 } else { 5 })
            .find(|parent| parent.join("WinOpt.slnx").is_file())?;
        std::fs::read(root.join(rel)).ok()?
    };
    serde_json::from_slice(&bytes).ok()
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn combo(ui: &mut Ui, id: &str, list: &[&str], index: &mut usize) {
    ComboBox::from_id_salt(id)
        .selected_text(list[*index])
        .show_ui(ui, |ui| {
            for (i, s) in list.iter().enumerate() {
                ui.selectable_value(index, i, *s);
            }
        });
}
const TYPES: [&str; 4] = ["", "MSI", "Win32", "Store"];
const CATEGORIES: [&str; 7] = [
    "", "video", "audio", "image", "archive", "document", "other",
];
const SORT: [&str; 5] = ["largest", "smallest", "oldest", "newest", "extension"];
impl State {
    pub fn new(page: usize) -> Self {
        Self {
            groups: [true; 3],
            rounds: 3,
            days: if page == 16 { 14 } else { 7 },
            ..Default::default()
        }
    }
    pub fn command(&self, i: usize, t: &str) -> Result<Vec<String>, String> {
        if i == 17 && t.starts_with("games --save ") && !self.title.trim().is_empty() {
            let mut a = arguments(t, self.input.trim())?;
            a.insert(a.len() - 1, self.title.trim().to_owned());
            return Ok(a);
        }
        if i == 9 && self.input.trim().is_empty() {
            return Ok(t.split_whitespace().take(2).map(String::from).collect());
        }
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        if matches!(i, 13 | 14) && t.contains('@') && !ids.is_empty() {
            let mut a = arguments(t, &ids[0])?;
            let flag = a[1].clone();
            a.pop();
            for name in &ids[1..] {
                a.extend(arguments(&format!("{flag} @"), name)?);
            }
            a.push("--yes".into());
            return Ok(a);
        }
        if i == 22 && t.contains("--only") && ids.is_empty() {
            return Err("Önce ayar seçin.".into());
        }
        let v = if (2..=7).contains(&i)
            || i == 10
            || (!ids.is_empty() && (t.contains("--only") || t == "apps upgrade @ --yes"))
        {
            ids.join(",")
        } else {
            self.input.clone()
        };
        let mut args = arguments(t, &v)?;
        if (i == 10 || (i == 11 && !ids.is_empty())) && t.contains('@') {
            args.splice(2..3, ids);
        }
        if t == "profiles export @" {
            if self.selected.is_empty() {
                return Err("Kaydetmek için en az bir ayar seçin.".into());
            }
            args.extend([
                "--only".into(),
                self.selected.iter().cloned().collect::<Vec<_>>().join(","),
            ]);
        }
        if matches!(t, "bench" | "bench --save") {
            args.extend(["--rounds".into(), self.rounds.to_string()]);
            if self.no_ping {
                args.push("--no-ping".into());
            }
        }
        if t.starts_with("apply ") {
            if self.restart && t.contains("--yes") {
                args.push("--restart-explorer".into());
            }
            if self.skip_point {
                args.push("--no-restore-point".into());
            }
        }
        if i == 16 && t != "storage --history" {
            let groups = ["temp", "dumps", "directx"]
                .into_iter()
                .zip(self.groups)
                .filter_map(|(g, yes)| yes.then_some(g))
                .collect::<Vec<_>>();
            if groups.is_empty() {
                return Err("En az bir temizlik grubu seçin.".into());
            }
            args.extend([
                "--days".into(),
                self.days.to_string(),
                "--groups".into(),
                groups.join(","),
            ]);
            if t.contains("--clean") && !self.selected.is_empty() {
                args.extend([
                    "--only".into(),
                    self.selected.iter().cloned().collect::<Vec<_>>().join(","),
                ]);
            }
            if t.contains("--only") && self.selected.is_empty() {
                return Err("Önce en az bir dosya seçin.".into());
            }
        }
        if i == 28 {
            args.extend(["--days".into(), self.days.to_string()])
        }
        if t == "apps installed" {
            if self.kind > 0 {
                args.extend(["--kind".into(), TYPES[self.kind].into()])
            }
            if self.size {
                args.push("--size".into());
            }
        }
        let files = t.contains("--large") || t.contains("--duplicates");
        if (files || t == "apps installed" || i == 28) && !self.query.trim().is_empty() {
            args.extend(arguments("--search @", &self.query)?);
        }
        if files && !self.export.is_empty() {
            args.extend(arguments("--export @", &self.export)?);
        }
        if t.contains("--large") {
            args.extend(["--sort".into(), SORT[self.sort].into()]);
            if self.kind > 0 {
                args.extend(["--category".into(), CATEGORIES[self.kind].into()])
            }
        }
        Ok(args)
    }
    pub fn options(&mut self, ui: &mut Ui, i: usize, p: Palette) {
        if i == 8 {
            ui.horizontal(|ui| {
                ui.label("Ölçüm turu");
                ui.add(Slider::new(&mut self.rounds, 1..=10));
                let mut ping = !self.no_ping;
                if ui.checkbox(&mut ping, "Ping ve jitter ölç").changed() {
                    self.no_ping = !ping;
                }
            });
            return;
        }
        if PAGES[i].actions.iter().any(|(_, t)| t.contains('@')) {
            ui.horizontal(|ui| {
                let hint = match i {
                    8 => "Yeni JSON dosyasının yolu",
                    9 => "Bağdaştırıcı adı • boşsa etkin bağlantı",
                    12 => "Profil veya paket kimliği",
                    15 => "Taranacak klasör",
                    17 => "Oyun dosyası (.exe)",
                    18 => "İşlem listesinden bir oyun veya diskten bir CSV seçin",
                    19 => "oemNN.inf veya GUID:revizyon",
                    22 => "Profil adı veya JSON yolu",
                    23 | 24 | 32 => "JSON dosyası",
                    31 => "Kaldırılacak uygulamanın kimliği",
                    _ => "Listeden seçin veya adını yazın",
                };
                let file = matches!(i, 15 | 17 | 18 | 22..=24 | 32);
                ui.add_sized(
                    [ui.available_width() - if file { 145. } else { 70. }, 34.],
                    TextEdit::singleline(&mut self.input)
                        .hint_text(hint)
                        .margin(8),
                );
                if file
                    && p.button(ui, "Seç", false).clicked()
                    && let Some(path) = pick(i == 15)
                {
                    self.input = path;
                }
                if ui
                    .button("Sil")
                    .on_hover_text("Giriş alanını temizle")
                    .clicked()
                {
                    self.input.clear()
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if matches!(i, 15 | 28 | 31) {
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .hint_text("Arama filtresi")
                        .desired_width(160.)
                        .margin(7),
                );
            }
            if i == 28 || i == 16 {
                for day in if i == 16 { [7, 14, 30] } else { [1, 7, 30] } {
                    ui.selectable_value(&mut self.days, day, format!("{day} gün"));
                }
            }
            if i == 16 {
                for (k, label) in ["Geçici", "Dökümler", "DirectX"].iter().enumerate() {
                    ui.checkbox(&mut self.groups[k], *label);
                }
                if !self.selected.is_empty() {
                    ui.label(format!("{} dosya seçildi", self.selected.len()));
                    if ui.button("Seçimi temizle").clicked() {
                        self.selected.clear();
                    }
                }
            }
            if i == 31 {
                combo(
                    ui,
                    "kind",
                    &["Tüm türler", "MSI", "Win32", "Store"],
                    &mut self.kind,
                );
                ui.checkbox(&mut self.size, "Boyuta göre");
            }
            if i == 17 {
                ui.add(
                    TextEdit::singleline(&mut self.title)
                        .hint_text("Profil için oyun adı (isteğe bağlı)")
                        .desired_width(275.),
                );
            }
            if i == 15 {
                combo(
                    ui,
                    "cat",
                    &[
                        "Tüm dosyalar",
                        "Video",
                        "Ses",
                        "Görsel",
                        "Arşiv",
                        "Belge",
                        "Diğer",
                    ],
                    &mut self.kind,
                );
                combo(
                    ui,
                    "sort",
                    &["En büyük", "En küçük", "En eski", "En yeni", "Uzantı"],
                    &mut self.sort,
                );
                ui.add(
                    TextEdit::singleline(&mut self.export)
                        .hint_text("CSV çıkış yolu (isteğe bağlı)")
                        .margin(7),
                );
            }
        });
    }
    pub fn profile_toolbar(&mut self, ui: &mut Ui, imported: &BTreeSet<String>) {
        use crate::presets::PRESETS;
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("profiles")
                .width(210.)
                .selected_text(
                    self.preset
                        .checked_sub(1)
                        .and_then(|i| PRESETS.get(i))
                        .map_or("Özel seçim", |r| r.title),
                )
                .show_ui(ui, |ui| {
                    for (j, r) in PRESETS.iter().enumerate() {
                        if ui
                            .selectable_label(self.preset == j + 1, r.title)
                            .on_hover_text(r.description)
                            .clicked()
                        {
                            self.load_preset(r.key);
                        }
                    }
                });
            if ui
                .add_enabled(
                    !imported.is_empty(),
                    Button::new(format!("Katalog seçimlerini getir ({})", imported.len())),
                )
                .clicked()
            {
                self.selected.clone_from(imported);
                self.preset = 0;
                self.query.clear();
                self.chosen_only = true;
            }
        });
        if let Some(p) = self.preset.checked_sub(1).and_then(|i| PRESETS.get(i)) {
            ui.label(p.description);
        }
    }
    pub fn load_preset(&mut self, key: &str) {
        if let Some((j, p)) = crate::presets::PRESETS
            .iter()
            .enumerate()
            .find(|(_, p)| p.key == key)
        {
            self.selected = p.ids.iter().map(|id| id.to_string()).collect();
            self.preset = j + 1;
            self.query.clear();
            self.chosen_only = true;
        }
    }
    pub fn catalog(&mut self, ui: &mut Ui, p: Palette, cat: &Value, i: usize) {
        let apps = i == 10;
        let Some(list) = cat[if apps { "apps" } else { "tweaks" }].as_array() else {
            ui.label("Katalog yüklenemedi.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Katalogda ara")
                    .margin(8)
                    .desired_width(180.),
            );
            if apps {
                if let Some(presets) = cat["presets"].as_array() {
                    ComboBox::from_id_salt("preset")
                        .selected_text("Paket seç")
                        .show_ui(ui, |ui| {
                            for (j, preset) in presets.iter().enumerate() {
                                if ui
                                    .selectable_label(self.preset == j + 1, field(preset, "title"))
                                    .clicked()
                                {
                                    self.preset = j + 1;
                                    self.selected = preset["apps"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter_map(|x| x.as_str().map(String::from))
                                        .collect();
                                }
                            }
                        });
                }
            } else if i == 22 {
                ui.checkbox(&mut self.chosen_only, "Yalnızca seçilenler");
            } else if p.button(ui, "Varsayılanları seç", false).clicked() {
                self.selected = list
                    .iter()
                    .filter(|v| v["default"] == true)
                    .map(|v| field(v, "id").into())
                    .collect();
            }
            if p.button(ui, "Seçimi temizle", false).clicked() {
                self.selected.clear();
                self.preset = 0;
                self.chosen_only = false;
            }
            ui.label(
                bold(
                    format!("{} / {} seçili", self.selected.len(), list.len()),
                    14.,
                )
                .color(p.accent),
            );
        });
        let search = fold(&self.query);
        let mut found = false;
        ScrollArea::vertical()
            .id_salt(("items", i))
            .max_height((ui.available_height() - 100.).max(230.))
            .show(ui, |ui| {
                for item in list {
                    let id = field(item, "id");
                    if self.chosen_only && !self.selected.contains(id) {
                        continue;
                    }
                    let title = field(item, if apps { "name" } else { "title" });
                    let desc = field(item, "description");
                    let cat = field(item, "category");
                    if !search.is_empty()
                        && !fold(&format!("{id} {title} {desc} {cat}")).contains(&search)
                    {
                        continue;
                    }
                    found = true;
                    let mut picked = self.selected.contains(id);
                    let risk = field(item, "risk");
                    let warning = !matches!(risk, "safe" | "");
                    p.card()
                        .inner_margin(12)
                        .stroke(Stroke::new(1_f32, if picked { p.accent } else { p.border }))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if ui
                                    .checkbox(&mut picked, bold(title, 15.))
                                    .on_hover_text(id)
                                    .changed()
                                {
                                    self.preset = 0;
                                    if picked {
                                        if let Some(group) = item["exclusiveGroup"].as_str() {
                                            for other in list
                                                .iter()
                                                .filter(|other| other["exclusiveGroup"] == group)
                                            {
                                                self.selected.remove(field(other, "id"));
                                            }
                                        }
                                        self.selected.insert(id.into());
                                    } else {
                                        self.selected.remove(id);
                                    }
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(cat).color(p.muted).size(13.));
                                    if warning {
                                        ui.label(RichText::new("Dikkat").color(p.warn))
                                            .on_hover_text(risk);
                                    }
                                });
                            });
                            ui.indent(id, |ui| {
                                ui.label(RichText::new(desc).size(14.).color(p.muted));
                                if let Some(s) = item["breaks"].as_str().filter(|s| !s.is_empty()) {
                                    ui.colored_label(p.warn, s);
                                }
                            });
                        });
                }
                if !found {
                    ui.label("Filtreye uyan sonuç bulunamadı.");
                }
            });
    }
    pub fn output(&mut self, ui: &mut Ui, p: Palette, i: usize) {
        let Some(result) = &self.result else { return };
        let (s, c) = match result {
            Ok(s) => (s, p.green),
            Err(s) => (s, p.warn),
        };
        p.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    bold(
                        if result.is_ok() {
                            "Tamamlandı"
                        } else {
                            "İşlem tamamlanamadı"
                        },
                        16.,
                    )
                    .color(c),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Kopyala").clicked() {
                        ui.ctx().copy_text(s.clone())
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.only)
                            .hint_text("Sonuçlarda ara")
                            .desired_width(135.)
                            .margin(6),
                    );
                });
            });
            ui.separator();
            if s.trim().is_empty() {
                ui.label("Gösterilecek ek bilgi yok.");
                return;
            }
            if let Some(map) = &self.map {
                self.drill = map.show(ui, p, &self.only);
                return;
            }
            let q = fold(&self.only);
            let rows = s
                .lines()
                .filter(|r| !r.trim().is_empty() && (q.is_empty() || fold(r).contains(&q)))
                .collect::<Vec<_>>();
            if rows.is_empty() {
                ui.label("Eşleşen satır yok.");
            }
            ScrollArea::both()
                .id_salt(("out", i, &self.last))
                .max_height(425.)
                .show_rows(ui, 20., rows.len(), |ui, range| {
                    for j in range {
                        let line = rows[j].trim_end();
                        let id = line.split('•').next().unwrap_or_default().trim();
                        let pkg = line.split('•').nth(1).unwrap_or_default().trim();
                        if matches!(i, 13 | 14)
                            && self.last.ends_with("--editable")
                            && line.contains('•')
                            || i == 10 && line.starts_with("* ")
                        {
                            let key = if i == 10 {
                                line.split_whitespace().nth(1).unwrap_or_default()
                            } else {
                                id
                            };
                            let mut selected = self.selected.contains(key);
                            if ui.checkbox(&mut selected, line).changed() {
                                if selected {
                                    self.selected.insert(key.into());
                                } else {
                                    self.selected.remove(key);
                                }
                            }
                        } else if (i == 12 && line.contains("• Kurulu •") && !pkg.is_empty())
                            || (i == 11 && line.starts_with("Paket • ") && !pkg.is_empty())
                        {
                            let mut selected = self.selected.contains(pkg);
                            if ui.checkbox(&mut selected, line).changed() {
                                if selected {
                                    self.selected.insert(pkg.into());
                                } else {
                                    self.selected.remove(pkg);
                                }
                            }
                        } else if i == 16
                            && id.len() == 24
                            && id.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            let mut selected = self.selected.contains(id);
                            if ui
                                .checkbox(&mut selected, line.split_once('•').map_or(line, |v| v.1))
                                .changed()
                            {
                                if selected {
                                    self.selected.insert(id.into());
                                } else {
                                    self.selected.remove(id);
                                }
                            }
                        } else if let Some(value) = choice(i, line, &self.last) {
                            if ui
                                .selectable_label(value == self.input, line.trim())
                                .on_hover_text("Seç")
                                .clicked()
                            {
                                self.input = value.to_string();
                            }
                        } else {
                            ui.add(
                                Label::new(RichText::new(line).size(14.))
                                    .extend()
                                    .selectable(true),
                            );
                        }
                    }
                });
        });
    }
}
fn choice<'a>(i: usize, line: &'a str, cmd: &str) -> Option<&'a str> {
    let line = line.trim();
    let first = line.split('•').next()?.trim();
    let val = match i {
        9 if line.contains("Mbit/sn") => first,
        12 if cmd == "debloat --profiles" && line.contains('•') => first,
        10 if line.starts_with("* ") => line.split_whitespace().nth(1)?,
        22 if line.contains('•') => first.split_whitespace().next()?,
        13 if line.ends_with("• Düzenlenebilir") => first,
        14 if line.contains('•') => first,
        17 if first.to_lowercase().ends_with(".exe") => first,
        18 if cmd.contains("--processes") => first.split_whitespace().next()?,
        19 if first.ends_with(".inf") || first.contains(':') => first,
        23 | 24 if line.ends_with(".json") => line.split('•').next_back()?.trim(),
        31 if cmd.starts_with("apps installed") && line.contains('•') => first,
        _ => return None,
    };
    (!val.is_empty() && !val.starts_with('-')).then_some(val)
}
pub fn save_path(ext: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut path = [0u16; 32768];
    let suffix = ext.encode_utf16().chain([0]).collect::<Vec<_>>();
    let filter = format!("{} (*.{ext})\0*.{ext}\0\0", ext.to_uppercase())
        .encode_utf16()
        .collect::<Vec<_>>();
    let mut f = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrDefExt: suffix.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    // File creation still uses create_new. The picker never authorizes an overwrite.
    if unsafe { GetSaveFileNameW(&mut f) } == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(
        &path[..path.iter().position(|n| *n == 0)?],
    ))
}
pub fn pick(folder: bool) -> Option<String> {
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::{Controls::Dialogs::*, Shell::*},
    };
    let mut path = [0u16; 32768];
    unsafe {
        if folder {
            let info = BROWSEINFOW {
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                ..Default::default()
            };
            let id = SHBrowseForFolderW(&info);
            if id.is_null() {
                return None;
            }
            let ok = SHGetPathFromIDListW(id, path.as_mut_ptr());
            CoTaskMemFree(id.cast());
            if ok == 0 {
                return None;
            }
        } else {
            let mut f = OPENFILENAMEW {
                lStructSize: size_of::<OPENFILENAMEW>() as u32,
                lpstrFile: path.as_mut_ptr(),
                nMaxFile: path.len() as u32,
                Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
                ..Default::default()
            };
            if GetOpenFileNameW(&mut f) == 0 {
                return None;
            }
        }
    }
    Some(String::from_utf16_lossy(
        &path[..path.iter().position(|n| *n == 0)?],
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_is_explicit() {
        let mut s = State::new(2);
        let t = PAGES[2].actions[3].1;
        assert!(s.command(2, t).is_err());
        s.selected.insert("test".into());
        assert!(s.command(2, t).unwrap().contains(&"test".into()));
    }
    #[test]
    fn multiple_packages_are_separate() {
        let mut s = State::new(10);
        s.selected.extend(["a".into(), "b".into()]);
        assert_eq!(
            s.command(10, "apps install @ --yes").unwrap(),
            ["apps", "install", "a", "b", "--yes"]
        );
    }
    #[test]
    fn turkish() {
        assert_eq!(fold("İŞLEMCİ"), fold("işlemci"));
    }
    #[test]
    fn selected_files_stay_selected() {
        let mut s = State::new(16);
        s.selected.insert("a".repeat(24));
        s.groups = [false, false, true];
        let a = s.command(16, "storage --clean --yes").unwrap();
        assert_eq!(a[6], "directx");
        assert_eq!(a[7], "--only");
        assert_eq!(a[8], "a".repeat(24));
        s.groups = [false; 3];
        assert!(s.command(16, "storage --clean --yes").is_err());
    }
    #[test]
    fn batch_uses_distinct_arguments() {
        let mut s = State::new(13);
        s.selected
            .extend(["Alpha Beta".into(), "Product.exe".into()]);
        assert_eq!(
            s.command(13, "startup --disable @ --yes").unwrap(),
            [
                "startup",
                "--disable",
                "Alpha Beta",
                "--disable",
                "Product.exe",
                "--yes"
            ]
        );
        s.selected.insert("--yes".into());
        assert!(s.command(13, "startup --disable @ --yes").is_err());
    }
}
