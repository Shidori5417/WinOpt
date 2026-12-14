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
        let run = ui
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
    pub input: String,
    pub query: String,
    pub result: Option<Report>,
    pub last: String,
    pub only: String,
    pub selected: BTreeSet<String>,
    pub days: usize,
    pub groups: [bool; 3],
    pub kind: usize,
    pub size: bool,
    pub preset: usize,
    pub restart: bool,
    pub skip_point: bool,
    pub chosen_only: bool,
    pub audit: Option<crate::tweak_report::Audit>,
    pub audit_error: Option<String>,
    pub scan_due: bool,
    pub game_exe: Option<String>,
    scroll_to_game: bool,
    pub pending_only: bool,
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
        _ => return None,
    };
    let path = crate::catalog_path::directory()
        .ok()?
        .join(format!("{name}.json"));
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(data.trim_start_matches('\u{feff}')).ok()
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
impl State {
    pub fn select_game(&mut self, cat: &mut Value, exe: Option<String>) {
        let Some(items) = cat["tweaks"].as_array_mut() else {
            return;
        };
        items.retain(|t| t["exclusiveGroup"] != "gaming.gpu");
        self.selected.retain(|id| !id.starts_with("gaming.gpu."));
        if let Some(path) = &exe {
            items.splice(0..0, crate::tweak_report::gpu_cards(path));
        }
        self.game_exe = exe;
        self.audit = None;
        self.audit_error = None;
        self.result = None;
        self.query.clear();
        self.pending_only = false;
        self.scroll_to_game = true;
        self.scan_due = true;
    }
    pub fn receive_audit(&mut self, cat: &Value, result: Report) {
        self.audit = None;
        self.audit_error = None;
        let parsed = result.and_then(|raw| {
            let rows: crate::tweak_report::Audit =
                serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            let list = cat["tweaks"].as_array().ok_or("Katalog eksik")?;
            if rows.len() != list.len()
                || list.iter().any(|item| {
                    rows.get(field(item, "id"))
                        .is_none_or(|r| r.applied > r.total)
                })
            {
                return Err("Denetim katalogla eşleşmedi. Yeniden tarayın.".into());
            }
            Ok(rows)
        });
        match parsed {
            Ok(rows) => {
                self.selected
                    .retain(|id| rows.get(id).is_some_and(|r| r.available()));
                self.audit = Some(rows);
            }
            Err(e) => self.audit_error = Some(e),
        }
    }
    fn choose_defaults(&mut self, list: &[Value]) {
        let Some(rows) = &self.audit else { return };
        self.selected = list
            .iter()
            .filter(|v| v["default"] == true)
            .map(|v| field(v, "id"))
            .filter(|id| rows.get(*id).is_some_and(|r| r.pending()))
            .map(str::to_owned)
            .collect();
    }
    pub fn new(page: usize) -> Self {
        Self {
            groups: [true; 3],
            days: if page == 16 { 14 } else { 7 },
            ..Default::default()
        }
    }
    pub fn command(&self, i: usize, t: &str) -> Result<Vec<String>, String> {
        self.command_with_ids(i, t, self.selected.iter().cloned().collect())
    }
    pub fn command_with_ids(
        &self,
        i: usize,
        t: &str,
        ids: Vec<String>,
    ) -> Result<Vec<String>, String> {
        if i == 17 && t.starts_with("games --save ") && !self.title.trim().is_empty() {
            let mut a = arguments(t, self.input.trim())?;
            a.insert(a.len() - 1, self.title.trim().to_owned());
            return Ok(a);
        }
        if i == 9 && self.input.trim().is_empty() {
            return Ok(t.split_whitespace().take(2).map(String::from).collect());
        }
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
        if i == 4
            && let Some(path) = &self.game_exe
            && (t.starts_with("audit ")
                || (t.starts_with("apply ") && ids.iter().any(|id| id.starts_with("gaming.gpu."))))
        {
            args.extend(["--game-exe".into(), path.clone()]);
        }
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
            if t.contains("--clean") && self.selected.is_empty() {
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
        if (t == "apps installed" || i == 28) && !self.query.trim().is_empty() {
            args.extend(arguments("--search @", &self.query)?);
        }
        Ok(args)
    }
    pub fn options(&mut self, ui: &mut Ui, i: usize, p: Palette) {
        if PAGES[i].actions.iter().any(|(_, t)| t.contains('@')) {
            ui.horizontal(|ui| {
                let hint = match i {
                    9 => "Bağdaştırıcı adı • boşsa etkin bağlantı",
                    12 => "Profil veya paket kimliği",
                    17 => "Oyun dosyası (.exe)",
                    18 => "PresentMon CSV dosyası seçin veya yolunu girin",
                    19 => "oemNN.inf veya GUID:revizyon",
                    22 => "Profil adı veya JSON yolu",
                    23 | 24 | 32 => "JSON dosyası",
                    31 => "Kaldırılacak uygulamanın kimliği",
                    _ => "Listeden seçin veya adını yazın",
                };
                let file = matches!(i, 17 | 18 | 22..=24 | 32);
                ui.add_sized(
                    [ui.available_width() - if file { 145. } else { 70. }, 34.],
                    TextEdit::singleline(&mut self.input)
                        .hint_text(hint)
                        .margin(8),
                );
                if file
                    && p.button(ui, "Seç", false).clicked()
                    && let Some(path) = pick(false)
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
        if !matches!(i, 16 | 17 | 28 | 31) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if matches!(i, 28 | 31) {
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
    pub fn selection_bar(&mut self, ui: &mut Ui, p: Palette, cat: &Value, busy: bool) -> bool {
        let mut warnings = 0;
        let mut admin = 0;
        for item in cat["tweaks"].as_array().into_iter().flatten() {
            let id = field(item, "id");
            if self.selected.contains(id) {
                warnings += usize::from(!matches!(field(item, "risk"), "safe" | ""));
                admin += usize::from(
                    self.audit
                        .as_ref()
                        .and_then(|rows| rows.get(id))
                        .is_some_and(|r| r.admin && r.pending()),
                );
            }
        }
        let mut review = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold(format!("{} seçili", self.selected.len()), 15.).color(p.accent));
            if warnings > 0 {
                ui.colored_label(p.warn, format!("{warnings} dikkat"));
            }
            if admin > 0 {
                ui.label(format!("{admin} yönetici izni"));
            }
            if ui
                .selectable_label(
                    self.chosen_only,
                    if self.chosen_only {
                        "Tümünü göster"
                    } else {
                        "Seçilenleri göster"
                    },
                )
                .clicked()
            {
                self.chosen_only = !self.chosen_only;
                self.query.clear();
                self.pending_only = false;
                self.scroll_to_game = true;
            }
            if busy {
                ui.label("İşlem sürüyor…");
            } else if self.audit.is_none() {
                ui.label("Önce durumu tarayın.");
            } else {
                review = p
                    .button(ui, "Değişiklikleri incele", true)
                    .on_hover_text("Ctrl+Enter ile önizlemeyi aç")
                    .clicked();
            }
        });
        review
    }
    pub fn catalog(&mut self, ui: &mut Ui, p: Palette, cat: &Value, i: usize) {
        let Some(list) = cat["tweaks"].as_array() else {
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
            if i == 22 {
                ui.checkbox(&mut self.chosen_only, "Yalnızca seçilenler");
            } else {
                ui.add_enabled_ui(self.audit.is_some(), |ui| {
                    ui.checkbox(&mut self.pending_only, "Eksikler");
                    if p.button(ui, "Varsayılanları seç", false)
                        .on_hover_text("Tüm katalogdaki eksik varsayılanları seç")
                        .clicked()
                    {
                        self.choose_defaults(list);
                    }
                });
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
        if self.selected.is_empty() {
            self.chosen_only = false;
        }
        if let Some(path) = &self.game_exe {
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(path);
            ui.horizontal(|ui| {
                ui.colored_label(p.muted, "Seçilen oyun");
                ui.add(Label::new(bold(name, 15.).color(p.accent)).truncate())
                    .on_hover_text(path);
            });
        }
        if let Some(rows) = &self.audit {
            let complete = rows
                .values()
                .filter(|r| r.available() && !r.pending())
                .count();
            let pending = rows.values().filter(|r| r.pending()).count();
            let failed = rows.values().filter(|r| r.error.is_some()).count();
            let unsupported = rows.len() - complete - pending - failed;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.green, format!("{complete} uygulanmış"));
                ui.colored_label(p.accent, format!("•  {pending} eksik veya kısmi"));
                if unsupported > 0 {
                    ui.colored_label(p.muted, format!("•  {unsupported} desteklenmiyor"));
                }
                if failed > 0 {
                    ui.colored_label(p.warn, format!("•  {failed} okunamadı"));
                }
            });
        } else if let Some(e) = &self.audit_error {
            ui.colored_label(p.warn, format!("Durum okunamadı. {e}"));
        } else if i != 22 {
            ui.label("Ayarların durumu denetleniyor…");
        }
        let search = fold(&self.query);
        let mut found = false;
        let mut scroll = ScrollArea::vertical().id_salt(("items", i));
        if std::mem::take(&mut self.scroll_to_game) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll
            .max_height((ui.available_height() - 8.).max(230.))
            .show(ui, |ui| {
                for item in list {
                    let id = field(item, "id");
                    let row = self.audit.as_ref().and_then(|rows| rows.get(id));
                    if self.pending_only && row.is_some_and(|r| !r.pending()) {
                        continue;
                    }
                    if self.chosen_only && !self.selected.contains(id) {
                        continue;
                    }
                    let title = field(item, "title");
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
                                    .add_enabled(
                                        i == 22 || row.is_some_and(|r| r.available()),
                                        Checkbox::new(&mut picked, bold(title, 15.)),
                                    )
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
                                        ui.colored_label(p.warn, "Dikkat");
                                    }
                                });
                            });
                            ui.indent(id, |ui| {
                                if let Some(r) = row {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(error) = &r.error {
                                            ui.colored_label(p.warn, "Okunamadı")
                                                .on_hover_text(error);
                                        } else if !r.available() {
                                            ui.colored_label(p.muted, "Desteklenmiyor");
                                        } else if !r.pending() {
                                            ui.colored_label(p.green, "Uygulanmış");
                                        } else if r.applied == 0 {
                                            ui.colored_label(p.accent, "Uygulanmamış");
                                        } else {
                                            ui.colored_label(
                                                p.warn,
                                                format!("Kısmi  •  {}/{} adım", r.applied, r.total),
                                            );
                                        }
                                        if r.admin {
                                            ui.colored_label(p.muted, "•  Yönetici izni gerekir");
                                        }
                                    });
                                }
                                if warning && field(item, "breaks").is_empty() {
                                    ui.colored_label(
                                        p.warn,
                                        "Bu ayar bazı Windows işlevlerini sınırlayabilir.",
                                    );
                                }
                                if !desc.is_empty() && item["exclusiveGroup"] != "gaming.gpu" {
                                    ui.label(RichText::new(desc).size(14.).color(p.muted));
                                }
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
    pick_filtered(folder, false)
}
pub fn pick_exe() -> Option<String> {
    pick_filtered(false, true)
}
fn pick_filtered(folder: bool, exe: bool) -> Option<String> {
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
            let filter = "Oyun (*.exe)\0*.exe\0\0".encode_utf16().collect::<Vec<_>>();
            let mut f = OPENFILENAMEW {
                lpstrFilter: if exe {
                    filter.as_ptr()
                } else {
                    std::ptr::null()
                },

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
    fn changing_game_drops_only_the_old_gpu_choice() {
        let mut state = State::new(4);
        let mut cat = catalog(4).unwrap();
        let exe = r"C:\Yeni Oyun\Türkçe, Test.exe";
        state.select_game(&mut cat, Some(exe.into()));
        state
            .selected
            .extend(["gaming.mode.on".into(), "gaming.gpu.2".into()]);
        let args = state.command(4, PAGES[4].actions[3].1).unwrap();
        assert!(args.windows(2).any(|w| w == ["--game-exe", exe]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--only", "gaming.gpu.2,gaming.mode.on"])
        );
        state.select_game(&mut cat, Some(r"C:\B.exe".into()));
        assert_eq!(cat["tweaks"].as_array().unwrap().len(), 7);
        assert_eq!(state.selected, BTreeSet::from(["gaming.mode.on".into()]));
        state.select_game(&mut cat, None);
        assert_eq!(cat["tweaks"].as_array().unwrap().len(), 4);
        assert!(
            !state
                .command(4, PAGES[4].actions[3].1)
                .unwrap()
                .contains(&"--game-exe".into())
        );
    }
    #[test]
    fn audit_defaults_exclude_complete_unavailable_and_failed_rows() {
        let mut s = State::new(2);
        let mut rows = serde_json::json!({});
        let mut list = vec![];
        for (id, total, applied, error) in [
            ("done", 2, 2, None),
            ("partial", 2, 1, None),
            ("missing", 1, 0, None),
            ("unsupported", 0, 0, None),
            ("error", 0, 0, Some("izin")),
            ("optional", 1, 0, None),
        ] {
            rows[id] =
                serde_json::json!({"total":total,"applied":applied,"admin":false,"error":error});
            list.push(serde_json::json!({"id":id,"default":id!="optional"}));
            s.selected.insert(id.to_owned());
        }
        let cat = serde_json::json!({"tweaks":list});
        s.receive_audit(&cat, Ok(rows.to_string()));
        assert_eq!(s.selected.len(), 4);
        s.choose_defaults(&list);
        assert_eq!(
            s.selected,
            BTreeSet::from(["missing".into(), "partial".into()])
        );
        rows["missing"]["applied"] = serde_json::json!(2);
        s.receive_audit(&cat, Ok(rows.to_string()));
        assert!(s.audit.is_none() && s.audit_error.is_some());
        s.receive_audit(&cat, Ok("{}".into()));
        assert!(s.audit.is_none() && s.audit_error.is_some());
    }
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
        assert!(s.command(16, "storage --clean --yes").is_err());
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
