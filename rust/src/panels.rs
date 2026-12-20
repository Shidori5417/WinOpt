use crate::{
    jobs::Report,
    pages::{PAGES, arguments},
    theme::*,
};
use egui::*;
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
    search: SearchMatches,
    scroll_to_game: bool,
    pub pending_only: bool,
}
// A State owns one catalog for its lifetime. Only select_game replaces rows.
// Keep just the last query and its matches. Audit and selection filters stay live.
#[derive(Default)]
struct SearchMatches {
    query: String,
    hits: Vec<bool>,
}
impl SearchMatches {
    fn update(&mut self, query: &str, list: &[Value]) {
        if query.is_empty() {
            self.query.clear();
            self.hits.clear();
            return;
        }
        if self.query == query && self.hits.len() == list.len() {
            return;
        }
        query.clone_into(&mut self.query);
        let needle = fold(query);
        self.hits.clear();
        self.hits.extend(list.iter().map(|item| {
            let text = ["id", "title", "description", "category"]
                .map(|key| field(item, key))
                .join(" ");
            fold(&text).contains(&needle)
        }));
    }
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
        .selected_text(*list.get(*index).unwrap_or(&""))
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
        self.search = SearchMatches::default();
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
            let flag = a.get(1).cloned().ok_or("Eksik komut seçeneği.")?;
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
                    p.checkbox(ui, &mut self.groups[k], *label);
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
                p.checkbox(ui, &mut self.size, "Boyuta göre");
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
        let p = Palette::get(!ui.visuals().dark_mode);
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(8_u8)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.muted, "Seçim için hazır profil");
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
                        .add_enabled_ui(!imported.is_empty(), |ui| {
                            p.button(
                                ui,
                                &format!("Katalog seçimlerini getir ({})", imported.len()),
                                false,
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.selected.clone_from(imported);
                        self.preset = 0;
                        self.query.clear();
                        self.chosen_only = true;
                    }
                });
                if let Some(preset) = self.preset.checked_sub(1).and_then(|i| PRESETS.get(i)) {
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(RichText::new(preset.description).size(13.5).color(p.muted))
                            .wrap(),
                    );
                }
            });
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
        let show_summary = |ui: &mut Ui, state: &mut Self| {
            ui.label(bold(format!("{} seçili", state.selected.len()), 15.).color(p.accent));
            if warnings > 0 {
                ui.colored_label(p.warn, format!("•  {warnings} dikkat"));
            }
            if admin > 0 {
                ui.colored_label(p.muted, format!("•  {admin} yönetici izni"));
            }
            if ui
                .selectable_label(
                    state.chosen_only,
                    if state.chosen_only {
                        "Tümünü göster"
                    } else {
                        "Seçilenleri göster"
                    },
                )
                .clicked()
            {
                state.chosen_only = !state.chosen_only;
                state.query.clear();
                state.pending_only = false;
                state.scroll_to_game = true;
            }
        };
        let show_action = |ui: &mut Ui, state: &Self, review: &mut bool| {
            if busy {
                ui.colored_label(p.muted, "İşlem sürüyor…");
            } else if state.audit.is_none() {
                ui.colored_label(p.muted, "Önce durumu tarayın.");
            } else {
                *review = p
                    .button(ui, "Değişiklikleri incele", true)
                    .on_hover_text("Ctrl+Enter ile önizlemeyi aç")
                    .clicked();
            }
        };
        if ui.available_width() >= 520.0 {
            ui.horizontal(|ui| {
                show_summary(ui, self);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    show_action(ui, self, &mut review);
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                show_summary(ui, self);
                show_action(ui, self, &mut review);
            });
        }
        review
    }
    fn toggle_item(&mut self, list: &[Value], item: &Value, id: &str, picked: bool) {
        self.preset = 0;
        if picked {
            if let Some(group) = item["exclusiveGroup"].as_str().filter(|g| !g.is_empty()) {
                for other in list.iter().filter(|other| other["exclusiveGroup"] == group) {
                    self.selected.remove(field(other, "id"));
                }
            }
            self.selected.insert(id.into());
        } else {
            self.selected.remove(id);
        }
    }
    fn draw_catalog_row(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        list: &[Value],
        item: &Value,
        i: usize,
        draw_divider: bool,
    ) {
        let id = field(item, "id");
        let title = field(item, "title");
        let desc = field(item, "description");
        let cat_label = field(item, "category");
        let risk = field(item, "risk");
        let warning = !matches!(risk, "safe" | "");
        let breaks = item["breaks"].as_str().filter(|s| !s.is_empty());
        let row = self.audit.as_ref().and_then(|rows| rows.get(id));
        let enabled = i == 22 || row.is_some_and(|r| r.available());
        let picked = self.selected.contains(id);
        let row_error = row.and_then(|r| r.error.as_deref()).map(str::to_owned);
        let dark = p.bg.r() < 128;

        let row_w = ui.available_width().max(240.0);
        let pad_x = 14.0_f32;
        let pad_y = 11.0_f32;
        let check_size = 18.0_f32;
        let check_gap = 12.0_f32;
        let content_offset_x = pad_x + check_size + check_gap;
        let content_w = (row_w - content_offset_x - pad_x).max(120.0);

        let title_ink = if enabled { p.fg } else { p.muted };
        let desc_ink = if enabled {
            p.muted
        } else {
            p.muted.gamma_multiply(0.85)
        };
        let warn_ink = if enabled {
            p.warn
        } else {
            p.panel
                .lerp_to_gamma(p.warn, if dark { 0.78 } else { 0.94 })
        };

        let painter = ui.painter();
        let warn_badge = warning.then(|| {
            let fill = p
                .panel
                .lerp_to_gamma(p.warn, if dark { 0.16 } else { 0.12 });
            make_badge(
                painter,
                "Dikkat",
                FontId::new(12.0, FontFamily::Name("bold".into())),
                warn_ink,
                fill,
                p.warn.gamma_multiply(if dark { 0.42 } else { 0.48 }),
            )
        });
        let cat_badge = (!cat_label.is_empty()).then(|| {
            make_badge(
                painter,
                cat_label,
                FontId::proportional(12.0),
                p.muted,
                p.sub.lerp_to_gamma(p.panel, 0.3),
                p.border.gamma_multiply(0.85),
            )
        });

        let tag_gap = 6.0_f32;
        let tags_w = match (&warn_badge, &cat_badge) {
            (Some(w), Some(c)) => w.size.x + tag_gap + c.size.x,
            (Some(w), None) => w.size.x,
            (None, Some(c)) => c.size.x,
            (None, None) => 0.0,
        };
        let tag_h = warn_badge
            .as_ref()
            .map_or(0.0_f32, |b| b.size.y)
            .max(cat_badge.as_ref().map_or(0.0_f32, |b| b.size.y));
        let inline_tags = tags_w > 0.0 && content_w - tags_w - 12.0 >= 220.0;
        let title_w = if inline_tags {
            content_w - tags_w - 12.0
        } else {
            content_w
        };

        let title_galley = wrap_text(
            painter,
            title,
            FontId::new(14.5, FontFamily::Name("bold".into())),
            title_ink,
            20.0,
            title_w,
        );
        let title_first_h = title_galley.rows.first().map_or(20.0, |r| r.height());
        let header_h = if inline_tags {
            title_galley.size().y.max(tag_h)
        } else if tags_w > 0.0 {
            title_galley.size().y + 5.0 + tag_h
        } else {
            title_galley.size().y
        };

        let status_info = row.map(|r| status_galley(painter, r, p, content_w - 12.0));
        let desc_galley = (!desc.is_empty() && item["exclusiveGroup"] != "gaming.gpu").then(|| {
            wrap_text(
                painter,
                desc,
                FontId::proportional(13.5),
                desc_ink,
                19.0,
                content_w,
            )
        });
        let risk_note = breaks
            .or_else(|| warning.then_some("Bu ayar bazı Windows işlevlerini sınırlayabilir."));
        let note_galley = risk_note.map(|s| {
            wrap_text(
                painter,
                s,
                FontId::proportional(13.0),
                warn_ink,
                18.0,
                content_w - 9.0,
            )
        });

        let block_gap = 5.0_f32;
        let mut body_h = header_h;
        if let Some((_, sg)) = &status_info {
            body_h += block_gap + sg.size().y;
        }
        if let Some(dg) = &desc_galley {
            body_h += block_gap + dg.size().y;
        }
        if let Some(ng) = &note_galley {
            body_h += block_gap + ng.size().y;
        }
        let row_height = (pad_y * 2.0 + body_h).max(44.0);

        let (_, row_rect) = ui.allocate_space(vec2(row_w, row_height));
        let row_id = Id::new(("catalog_row", i, id));
        let response = ui
            .add_enabled_ui(enabled, |ui| ui.interact(row_rect, row_id, Sense::click()))
            .inner;
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, picked, title));
        if response.gained_focus() {
            response.scroll_to_me(None);
        }

        let toggle_allowed = enabled
            && !ui.input(|inp| {
                inp.modifiers.ctrl
                    || inp.modifiers.alt
                    || inp.modifiers.command
                    || inp.events.iter().any(|e| {
                        matches!(
                            e,
                            Event::Key {
                                key: Key::Space | Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if modifiers.ctrl || modifiers.alt || modifiers.command
                        )
                    })
            });
        if toggle_allowed && response.clicked() {
            self.toggle_item(list, item, id, !picked);
        }

        if ui.is_rect_visible(row_rect) {
            let ctx = ui.ctx().clone();
            let anim_time = ui.style().animation_time;
            let hover_t = row_anim(
                &ctx,
                row_id.with("h"),
                anim_time,
                enabled && response.hovered(),
            );
            let press_t = row_anim(
                &ctx,
                row_id.with("p"),
                anim_time,
                enabled && response.is_pointer_button_down_on(),
            );
            let focus_t = row_anim(
                &ctx,
                row_id.with("f"),
                anim_time,
                enabled && response.has_focus(),
            );
            let select_t = row_anim(&ctx, row_id.with("s"), anim_time, picked);

            let selected_fill = p
                .panel
                .lerp_to_gamma(p.accent, if dark { 0.14 } else { 0.09 });
            let selected_hover_fill = p
                .panel
                .lerp_to_gamma(p.accent, if dark { 0.20 } else { 0.12 });
            let hover_fill = if dark { rgb(0x202024) } else { rgb(0xe8e8ec) };
            let mut row_fill = p
                .panel
                .lerp_to_gamma(hover_fill, hover_t * (1.0 - select_t))
                .lerp_to_gamma(
                    selected_fill.lerp_to_gamma(selected_hover_fill, hover_t),
                    select_t,
                );
            if press_t > 0.01 {
                row_fill = row_fill.lerp_to_gamma(p.sub, 0.35 * press_t);
            }

            let painter = ui.painter();
            painter.rect_filled(row_rect, 0.0, row_fill);

            if select_t > 0.01 {
                let bar_h = (row_rect.height() - 14.0).max(16.0) * select_t;
                let rail = Rect::from_center_size(
                    pos2(row_rect.left() + 3.0, row_rect.center().y),
                    vec2(3.0, bar_h),
                );
                painter.rect_filled(rail, 1.5, p.accent.gamma_multiply(select_t));
            } else if hover_t > 0.01 && enabled {
                let bar_h = (row_rect.height() - 20.0).max(12.0) * hover_t;
                let rail = Rect::from_center_size(
                    pos2(row_rect.left() + 2.5, row_rect.center().y),
                    vec2(2.0, bar_h),
                );
                painter.rect_filled(rail, 1.0, p.accent.gamma_multiply(0.35 * hover_t));
            }

            if focus_t > 0.01 {
                painter.rect_stroke(
                    row_rect.shrink(1.5),
                    5.0,
                    Stroke::new(1.5_f32, p.accent.gamma_multiply(focus_t)),
                    StrokeKind::Inside,
                );
            }

            let content_left = row_rect.left() + content_offset_x;
            let content_right = row_rect.right() - pad_x;
            let mut cursor_y = row_rect.top() + pad_y;

            let check_center = pos2(
                row_rect.left() + pad_x + check_size * 0.5,
                cursor_y + title_first_h * 0.5,
            );
            let box_rect = Rect::from_center_size(check_center, Vec2::splat(check_size));
            paint_checkbox_indicator(painter, box_rect, p, enabled, select_t, hover_t, focus_t);

            painter.galley(
                pos2(content_left, cursor_y),
                title_galley.clone(),
                title_ink,
            );

            if inline_tags {
                let tag_y = cursor_y + (title_first_h - tag_h) * 0.5;
                let mut right_x = content_right;
                if let Some(cb) = cat_badge {
                    let rect = Rect::from_min_size(pos2(right_x - cb.size.x, tag_y), cb.size);
                    paint_badge(painter, rect, cb);
                    right_x = rect.left() - tag_gap;
                }
                if let Some(wb) = warn_badge {
                    let rect = Rect::from_min_size(pos2(right_x - wb.size.x, tag_y), wb.size);
                    paint_badge(painter, rect, wb);
                }
            } else if tags_w > 0.0 {
                let tag_y = cursor_y + title_galley.size().y + 5.0;
                let mut left_x = content_left;
                if let Some(wb) = warn_badge {
                    let rect = Rect::from_min_size(pos2(left_x, tag_y), wb.size);
                    paint_badge(painter, rect, wb);
                    left_x = rect.right() + tag_gap;
                }
                if let Some(cb) = cat_badge {
                    let rect = Rect::from_min_size(pos2(left_x, tag_y), cb.size);
                    paint_badge(painter, rect, cb);
                }
            }
            cursor_y += header_h;

            if let Some((dot_color, sg)) = status_info {
                cursor_y += block_gap;
                let first_h = sg.rows.first().map_or(17.5, |r| r.height());
                painter.circle_filled(
                    pos2(content_left + 3.0, cursor_y + first_h * 0.5),
                    3.0,
                    if enabled {
                        dot_color
                    } else {
                        dot_color.gamma_multiply(0.85)
                    },
                );
                painter.galley(pos2(content_left + 12.0, cursor_y), sg.clone(), p.muted);
                cursor_y += sg.size().y;
            }

            if let Some(dg) = desc_galley {
                cursor_y += block_gap;
                painter.galley(pos2(content_left, cursor_y), dg.clone(), desc_ink);
                cursor_y += dg.size().y;
            }

            if let Some(ng) = note_galley {
                cursor_y += block_gap;
                let bar = Rect::from_min_size(
                    pos2(content_left, cursor_y + 2.0),
                    vec2(2.5, (ng.size().y - 4.0).max(12.0)),
                );
                painter.rect_filled(bar, 1.25, warn_ink.gamma_multiply(0.85));
                painter.galley(pos2(content_left + 9.0, cursor_y), ng, warn_ink);
            }

            if draw_divider {
                painter.hline(
                    (row_rect.left() + 12.0)..=(row_rect.right() - 12.0),
                    row_rect.bottom(),
                    Stroke::new(1.0_f32, p.border.gamma_multiply(0.75)),
                );
            }
        }

        let response = if let Some(error) = row_error {
            response.on_hover_text(format!("{id}\nHata: {error}"))
        } else {
            response.on_hover_text(id)
        };
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
    pub fn catalog(&mut self, ui: &mut Ui, p: Palette, cat: &Value, i: usize) {
        let Some(list) = cat["tweaks"].as_array() else {
            ui.label("Katalog yüklenemedi.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let search_w = (ui.available_width() * 0.28).clamp(170.0, 235.0);
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Katalogda ara")
                    .margin(8)
                    .desired_width(search_w),
            );
            if !self.query.is_empty()
                && ui
                    .small_button("×")
                    .on_hover_text("Aramayı temizle")
                    .clicked()
            {
                self.query.clear();
            }
            if i == 22 {
                ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                    p.checkbox(ui, &mut self.chosen_only, "Yalnızca seçilenler")
                });
            } else {
                ui.add_enabled_ui(self.audit.is_some(), |ui| {
                    p.checkbox(ui, &mut self.pending_only, "Eksikler");
                    if p.button(ui, "Varsayılanları seç", false)
                        .on_hover_text("Tüm katalogdaki eksik varsayılanları seç")
                        .clicked()
                    {
                        self.choose_defaults(list);
                    }
                });
            }
            if ui
                .add_enabled_ui(!self.selected.is_empty(), |ui| {
                    p.button(ui, "Seçimi temizle", false)
                })
                .inner
                .clicked()
            {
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
        self.search.update(&self.query, list);
        let visible: Vec<&Value> = list
            .iter()
            .enumerate()
            .filter(|(index, item)| {
                if !self.query.is_empty() && !self.search.hits[*index] {
                    return false;
                }
                let id = field(item, "id");
                let row = self.audit.as_ref().and_then(|rows| rows.get(id));
                if self.pending_only && row.is_some_and(|r| !r.pending()) {
                    return false;
                }
                if self.chosen_only && !self.selected.contains(id) {
                    return false;
                }
                true
            })
            .map(|(_, item)| item)
            .collect();
        let filtered = !self.query.is_empty() || self.pending_only || self.chosen_only;
        if let Some(rows) = &self.audit {
            let complete = rows
                .values()
                .filter(|r| r.available() && !r.pending())
                .count();
            let pending = rows.values().filter(|r| r.pending()).count();
            let failed = rows.values().filter(|r| r.error.is_some()).count();
            let unsupported = rows.len().saturating_sub(complete + pending + failed);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.green, format!("{complete} uygulanmış"));
                ui.colored_label(p.accent, format!("•  {pending} eksik veya kısmi"));
                if unsupported > 0 {
                    ui.colored_label(p.muted, format!("•  {unsupported} desteklenmiyor"));
                }
                if failed > 0 {
                    ui.colored_label(p.warn, format!("•  {failed} okunamadı"));
                }
                if filtered {
                    ui.colored_label(
                        p.muted,
                        format!("•  {} / {} gösteriliyor", visible.len(), list.len()),
                    );
                }
            });
        } else if let Some(e) = &self.audit_error {
            ui.colored_label(p.warn, format!("Durum okunamadı. {e}"));
        } else if i != 22 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.colored_label(p.muted, "Ayarların durumu denetleniyor…");
            });
        } else if filtered {
            ui.colored_label(
                p.muted,
                format!("{} / {} ayar gösteriliyor", visible.len(), list.len()),
            );
        }
        ui.add_space(4.0);
        let list_max_h = (ui.available_height() - 8.0).max(230.0);
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(8_u8)
            .inner_margin(Margin::same(1))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut scroll = ScrollArea::vertical()
                    .id_salt(("items", i))
                    .auto_shrink([false, false])
                    .max_height(list_max_h);
                if std::mem::take(&mut self.scroll_to_game) {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if visible.is_empty() {
                        Frame::new()
                            .inner_margin(Margin::symmetric(16, 24))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical_centered(|ui| {
                                    ui.colored_label(p.muted, "Filtreye uyan sonuç bulunamadı.");
                                });
                            });
                    } else {
                        for (idx, item) in visible.iter().enumerate() {
                            self.draw_catalog_row(ui, p, list, item, i, idx + 1 < visible.len());
                        }
                    }
                });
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
                            if p.checkbox(ui, &mut selected, line).changed() {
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
                            if p.checkbox(ui, &mut selected, line).changed() {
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
                            if p.checkbox(
                                ui,
                                &mut selected,
                                line.split_once('•').map_or(line, |v| v.1),
                            )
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
struct TagBadge {
    galley: std::sync::Arc<Galley>,
    size: Vec2,
    fill: Color32,
    stroke: Color32,
    ink: Color32,
}

/// Lays out text wrapped cleanly at `max_width` with explicit line height.
fn wrap_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    max_width: f32,
) -> std::sync::Arc<Galley> {
    let mut job = text::LayoutJob {
        wrap: text::TextWrapping::wrap_at_width(max_width.max(40.0)),
        ..Default::default()
    };
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font,
            color,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
    painter.layout_job(job)
}

/// Samples a smooth interaction animation weight, snapping immediately when motion is disabled.
fn row_anim(ctx: &Context, id: Id, anim_time: f32, target: bool) -> f32 {
    if anim_time <= 0.0 {
        return if target { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, target, 0.12, emath::easing::cubic_out)
}

/// Creates a compact metadata or warning pill badge.
fn make_badge(
    painter: &Painter,
    text: &str,
    font: FontId,
    ink: Color32,
    fill: Color32,
    stroke: Color32,
) -> TagBadge {
    let galley = painter.layout_no_wrap(text.to_owned(), font, ink);
    let pad = vec2(7.0, 2.5);
    let size = galley.size() + pad * 2.0;
    TagBadge {
        galley,
        size,
        fill,
        stroke,
        ink,
    }
}

/// Paints a pill badge inside `rect`.
fn paint_badge(painter: &Painter, rect: Rect, badge: TagBadge) {
    painter.rect_filled(rect, 4.0, badge.fill);
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, badge.stroke),
        StrokeKind::Inside,
    );
    let pos = Align2::CENTER_CENTER
        .anchor_size(rect.center(), badge.galley.size())
        .min;
    painter.galley(pos, badge.galley, badge.ink);
}

/// Builds the wrapped audit status and admin permission galley for a setting row.
fn status_galley(
    painter: &Painter,
    row: &crate::tweak_report::Row,
    p: Palette,
    max_width: f32,
) -> (Color32, std::sync::Arc<Galley>) {
    let (color, label) = if row.error.is_some() {
        (p.warn, "Okunamadı".to_string())
    } else if !row.available() {
        (p.muted, "Desteklenmiyor".to_string())
    } else if !row.pending() {
        (p.green, "Uygulanmış".to_string())
    } else if row.applied == 0 {
        (p.accent, "Uygulanmamış".to_string())
    } else {
        (
            p.warn,
            format!("Kısmi  •  {}/{} adım", row.applied, row.total),
        )
    };
    let mut job = text::LayoutJob {
        wrap: text::TextWrapping::wrap_at_width(max_width.max(40.0)),
        ..Default::default()
    };
    job.append(
        &label,
        0.0,
        TextFormat {
            font_id: FontId::new(12.5, FontFamily::Name("bold".into())),
            color,
            line_height: Some(17.5),
            ..Default::default()
        },
    );
    if row.admin {
        job.append(
            "  •  Yönetici izni gerekir",
            0.0,
            TextFormat {
                font_id: FontId::proportional(12.5),
                color: p.muted,
                line_height: Some(17.5),
                ..Default::default()
            },
        );
    }
    (color, painter.layout_job(job))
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
    #[test]
    fn search_cache_preserves_turkish_matches_and_invalidates_replaced_rows() {
        let mut state = State::new(4);
        let mut cat = catalog(4).unwrap();
        let list = cat["tweaks"].as_array().unwrap();
        for needle in ["İ", "I", "ı", "i", "oyun", "gaming", "xyzzy"] {
            state.search.update(needle, list);
            let expected: Vec<_> = list
                .iter()
                .map(|v| {
                    fold(&format!(
                        "{} {} {} {}",
                        field(v, "id"),
                        field(v, "title"),
                        field(v, "description"),
                        field(v, "category")
                    ))
                    .contains(&fold(needle))
                })
                .collect();
            assert_eq!(state.search.hits, expected);
        }
        state.select_game(&mut cat, Some(r"C:\App.exe".into()));
        assert!(state.search.hits.is_empty());
        state
            .search
            .update("gpu", cat["tweaks"].as_array().unwrap());
        assert!(state.search.hits[0]);
        state.search.update("", &[]);
        assert!(state.search.hits.is_empty());
    }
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

    fn test_context() -> Context {
        let ctx = Context::default();
        fonts(&ctx);
        ctx
    }

    fn run_catalog_frame(
        ctx: &Context,
        state: &mut State,
        cat: &Value,
        page: usize,
        light: bool,
        size: [f32; 2],
        events: Vec<Event>,
    ) {
        let p = Palette::get(light);
        let next_t = ctx.input(|i| i.time + 0.5);
        let raw = RawInput {
            time: Some(next_t),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(size))),
            focused: true,
            events,
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            p.apply(ctx, light);
            ctx.style_mut(|s| s.animation_time = 0.0);
            if (2..=7).contains(&page) && !state.selected.is_empty() {
                TopBottomPanel::bottom("sel_test").show(ctx, |ui| {
                    let _ = state.selection_bar(ui, p, cat, false);
                });
            }
            CentralPanel::default().show(ctx, |ui| {
                if page == 22 {
                    state.profile_toolbar(ui, &BTreeSet::new());
                }
                state.catalog(ui, p, cat, page);
            });
        });
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn catalog_keyboard_checkbox_and_selection_safety() {
        let ctx = test_context();
        let cat = serde_json::json!({
            "id": "gizlilik",
            "tweaks": [
                {
                    "id": "safe.one",
                    "category": "Telemetri",
                    "title": "Güvenli ayar",
                    "description": "Açıklama satırı",
                    "risk": "safe"
                },
                {
                    "id": "excl.a",
                    "category": "Plan",
                    "title": "Özel grup A",
                    "exclusiveGroup": "g1",
                    "risk": "safe"
                },
                {
                    "id": "excl.b",
                    "category": "Plan",
                    "title": "Özel grup B",
                    "exclusiveGroup": "g1",
                    "risk": "safe"
                },
                {
                    "id": "unsupported.item",
                    "category": "Telemetri",
                    "title": "Desteklenmeyen ayar",
                    "risk": "safe"
                },
                {
                    "id": "error.item",
                    "category": "Telemetri",
                    "title": "Hatalı ayar",
                    "risk": "moderate",
                    "breaks": "Kısıtlama uyarısı"
                }
            ]
        });
        let mut state = State::new(2);
        // Before audit completes, rows are disabled and Space cannot select anything.
        run_catalog_frame(&ctx, &mut state, &cat, 2, false, [960.0, 610.0], vec![]);
        let row_id = Id::new(("catalog_row", 2usize, "safe.one"));
        ctx.memory_mut(|m| m.request_focus(row_id));
        run_catalog_frame(
            &ctx,
            &mut state,
            &cat,
            2,
            false,
            [960.0, 610.0],
            vec![key_event(Key::Space, Modifiers::NONE)],
        );
        assert!(state.selected.is_empty());

        let audit = serde_json::json!({
            "safe.one": {"total": 1, "applied": 0, "admin": true, "error": null},
            "excl.a": {"total": 1, "applied": 0, "admin": false, "error": null},
            "excl.b": {"total": 1, "applied": 0, "admin": false, "error": null},
            "unsupported.item": {"total": 0, "applied": 0, "admin": false, "error": null},
            "error.item": {"total": 1, "applied": 0, "admin": false, "error": "izin yok"}
        });
        state.receive_audit(&cat, Ok(audit.to_string()));

        // Focus available row and toggle on with Space, then toggle off with Enter.
        run_catalog_frame(&ctx, &mut state, &cat, 2, false, [960.0, 610.0], vec![]);
        ctx.memory_mut(|m| m.request_focus(row_id));
        run_catalog_frame(
            &ctx,
            &mut state,
            &cat,
            2,
            false,
            [960.0, 610.0],
            vec![key_event(Key::Space, Modifiers::NONE)],
        );
        assert_eq!(state.selected, BTreeSet::from(["safe.one".to_string()]));

        // Ctrl+Enter must never toggle the focused checkbox.
        run_catalog_frame(
            &ctx,
            &mut state,
            &cat,
            2,
            false,
            [960.0, 610.0],
            vec![key_event(Key::Enter, Modifiers::CTRL)],
        );
        assert_eq!(state.selected, BTreeSet::from(["safe.one".to_string()]));

        // Plain Enter toggles off.
        run_catalog_frame(
            &ctx,
            &mut state,
            &cat,
            2,
            false,
            [960.0, 610.0],
            vec![key_event(Key::Enter, Modifiers::NONE)],
        );
        assert!(state.selected.is_empty());

        // Exclusive group selection replaces prior member in the same group.
        for id in ["excl.a", "excl.b"] {
            ctx.memory_mut(|m| m.request_focus(Id::new(("catalog_row", 2usize, id))));
            run_catalog_frame(
                &ctx,
                &mut state,
                &cat,
                2,
                false,
                [960.0, 610.0],
                vec![key_event(Key::Space, Modifiers::NONE)],
            );
        }
        assert_eq!(state.selected, BTreeSet::from(["excl.b".to_string()]));
        state.selected.clear();

        // Unsupported and errored rows remain unfocusable / untoggleable.
        for blocked in ["unsupported.item", "error.item"] {
            let blocked_id = Id::new(("catalog_row", 2usize, blocked));
            ctx.memory_mut(|m| m.request_focus(blocked_id));
            run_catalog_frame(
                &ctx,
                &mut state,
                &cat,
                2,
                false,
                [960.0, 610.0],
                vec![key_event(Key::Space, Modifiers::NONE)],
            );
            assert!(state.selected.is_empty());
        }
    }

    #[test]
    fn catalog_and_profiles_render_across_viewports_and_themes() {
        let cat = catalog(2).unwrap();
        let audit_rows: serde_json::Map<String, Value> = cat["tweaks"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let id = field(item, "id").to_string();
                let row = serde_json::json!({
                    "total": 2,
                    "applied": if idx % 3 == 0 { 2 } else { 0 },
                    "admin": idx % 2 == 0,
                    "error": null
                });
                (id, row)
            })
            .collect();

        for size in [[960.0, 610.0], [1180.0, 800.0]] {
            for light in [true, false] {
                let ctx = test_context();
                let mut state = State::new(2);
                state.receive_audit(&cat, Ok(Value::Object(audit_rows.clone()).to_string()));
                state.choose_defaults(cat["tweaks"].as_array().unwrap());
                for _ in 0..3 {
                    run_catalog_frame(&ctx, &mut state, &cat, 2, light, size, vec![]);
                }
                assert!(!ctx.has_requested_repaint());

                let mut profiles = State::new(22);
                profiles.load_preset("oyun");
                let profile_ctx = test_context();
                for _ in 0..3 {
                    run_catalog_frame(&profile_ctx, &mut profiles, &cat, 22, light, size, vec![]);
                }
                assert!(!profile_ctx.has_requested_repaint());
            }
        }
    }

    #[test]
    fn row_surface_contrast_meets_accessibility_threshold() {
        fn luminance(c: Color32) -> f64 {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| {
                let x = f64::from(v) / 255.0;
                if x <= 0.04045 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        }
        fn contrast(a: Color32, b: Color32) -> f64 {
            let la = luminance(a);
            let lb = luminance(b);
            la.max(lb) / la.min(lb)
        }

        for light in [true, false] {
            let p = Palette::get(light);
            let selected_bg = p
                .panel
                .lerp_to_gamma(p.accent, if light { 0.09 } else { 0.14 });
            let selected_hover_bg = p
                .panel
                .lerp_to_gamma(p.accent, if light { 0.12 } else { 0.20 });
            let warn_pill_bg = p
                .panel
                .lerp_to_gamma(p.warn, if light { 0.12 } else { 0.16 });
            let disabled_warn_ink = p
                .panel
                .lerp_to_gamma(p.warn, if light { 0.94 } else { 0.78 });
            for bg in [p.panel, selected_bg, selected_hover_bg] {
                for ink in [p.fg, p.muted, p.accent, p.green, p.warn] {
                    assert!(
                        contrast(bg, ink) >= 4.5,
                        "light={light} bg={bg:?} ink={ink:?}"
                    );
                }
            }
            assert!(contrast(warn_pill_bg, p.warn) >= 4.5);
            assert!(contrast(warn_pill_bg, disabled_warn_ink) >= 4.5);
            assert!(contrast(p.panel, disabled_warn_ink) >= 4.5);
            let check_ink = if light { Color32::WHITE } else { p.bg };
            assert!(contrast(p.accent, check_ink) >= 4.5);
        }
    }
    #[test]
    fn out_of_range_combo_index_does_not_panic() {
        let ctx = Context::default();
        let mut idx = 99;
        let _ = ctx.run(RawInput::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                combo(ui, "test-combo", &["A", "B"], &mut idx);
            });
        });
    }
}
