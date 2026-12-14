//! Interactive health report. Search and pagination never invoke a second scan.
use crate::{
    health_report::{Event, Report},
    panels::fold,
    theme::*,
};
use eframe::egui::*;
use std::collections::BTreeMap;
const PAGE: usize = 8;
const FILTERS: [&str; 5] = ["Tümü", "Kritik", "Sistem", "Çökme", "Donma"];
const DAYS: [u32; 3] = [1, 7, 30];
fn category(kind: &str) -> usize {
    match kind {
        "critical" => 1,
        "system" => 2,
        "crash" => 3,
        "hang" => 4,
        _ => 0,
    }
}
fn accepts(filter: usize, event: &Event) -> bool {
    let kind = category(&event.kind);
    filter == 0 || filter == kind || (filter == 2 && kind == 1)
}
#[derive(Default)]
struct Model {
    report: Option<Report>,
    search_keys: Vec<String>,
    matches: Vec<usize>,
    repeated: Vec<(String, usize)>,
    counts: [usize; 5],
    offset: usize,
}
impl Model {
    fn load(&mut self, report: Report) {
        self.counts = [0; 5];
        self.search_keys.clear();
        for event in &report.events {
            let k = category(&event.kind);
            self.counts[k] += 1;
            self.search_keys.push(fold(&format!(
                "{} {} {} {}",
                event.name, event.id, event.time, FILTERS[k]
            )));
        }
        self.report = Some(report);
    }
    fn filter(&mut self, kind: usize, query: &str) {
        self.offset = 0;
        self.matches.clear();
        self.repeated.clear();
        let Some(report) = &self.report else { return };
        let needle = fold(query.trim());
        let mut groups = BTreeMap::new();
        for (i, e) in report.events.iter().enumerate() {
            if accepts(kind, e) && self.search_keys[i].contains(&needle) {
                self.matches.push(i);
                *groups.entry((&e.name, e.id)).or_insert(0usize) += 1;
            }
        }
        self.repeated = groups
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|((name, id), n)| (format!("{name} ({id})"), n))
            .collect();
        self.repeated.sort_by_key(|r| std::cmp::Reverse(r.1));
        self.repeated.truncate(5);
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.offset..(self.offset + PAGE).min(self.matches.len())
    }
    fn advance(&mut self, next: bool) {
        if next {
            if self.offset + PAGE < self.matches.len() {
                self.offset += PAGE
            }
        } else {
            self.offset = self.offset.saturating_sub(PAGE)
        }
    }
}
pub struct Health {
    model: Model,
    period: usize,
    filter: usize,
    query: String,
    error: Option<String>,
    pub refresh: bool,
}
impl Default for Health {
    fn default() -> Self {
        Self {
            model: Model::default(),
            period: 1,
            filter: 0,
            query: String::new(),
            error: None,
            refresh: true,
        }
    }
}
impl Health {
    pub fn request(&mut self) -> Vec<String> {
        self.refresh = false;
        self.error = None;
        vec![
            "health".into(),
            "--json".into(),
            "--days".into(),
            DAYS[self.period].to_string(),
        ]
    }
    pub fn receive(&mut self, data: Result<String, String>) {
        match data.and_then(|raw| {
            serde_json::from_str::<Report>(&raw)
                .map_err(|e| format!("Sağlık raporu okunamadı • {e}"))
        }) {
            Ok(report) if report.days == DAYS[self.period] => {
                self.model.load(report);
                self.model.filter(self.filter, &self.query);
                self.error = None;
            }
            Ok(_) => self.error = Some("Rapor dönemi değişti. Yenileyin.".into()),
            Err(e) => self.error = Some(e),
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool, loading: bool) -> Option<usize> {
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Sistem sağlığı", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Yenile", true).clicked() {
                        self.refresh = true
                    }
                    for (k, label) in [(2, "30 gün"), (1, "7 gün"), (0, "24 saat")] {
                        if ui.selectable_value(&mut self.period, k, label).changed() {
                            self.model = Model::default();
                            self.refresh = true;
                        }
                    }
                });
            });
        });
        if loading || self.refresh {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.colored_label(
                    p.muted,
                    if loading {
                        "Windows günlükleri okunuyor…"
                    } else {
                        "Tarama bekliyor…"
                    },
                );
            });
        }
        if let Some(e) = &self.error {
            ui.colored_label(p.warn, e);
        }
        let Some(report) = &self.model.report else {
            return None;
        };
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                p.muted,
                format!(
                    "Son ölçüm {}    /    {} olay",
                    report.captured,
                    report.events.len()
                ),
            );
            ui.add_space(12.);
            for (i, label) in [
                (19, "Sürücüler"),
                (27, "Test merkezi"),
                (29, "Windows onarımı"),
            ] {
                if ui.link(label).clicked() {
                    target = Some(i)
                }
            }
        });
        for e in &report.errors {
            ui.colored_label(p.warn, e);
        }
        if report.truncated {
            ui.colored_label(
                p.warn,
                "Kayıt sınırına ulaşıldı. Kararlılık puanı için daha kısa bir dönem seçin.",
            );
        }
        ui.add_space(4.);
        summary(ui, p, report, &self.model.counts);
        ui.add_space(6.);
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Olay geçmişi", 19.));
            for (i, label) in FILTERS.iter().enumerate() {
                changed |= ui.selectable_value(&mut self.filter, i, *label).changed()
            }
            changed |= ui
                .add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width((ui.available_width() - 40.).clamp(165., 380.))
                        .hint_text("Uygulama, kaynak veya olay no."),
                )
                .changed();
            if !self.query.is_empty()
                && ui
                    .small_button("Temizle")
                    .on_hover_text("Aramayı temizle")
                    .clicked()
            {
                self.query.clear();
                changed = true
            }
        });
        if changed {
            self.model.filter(self.filter, &self.query)
        }
        table(ui, p, &mut self.model);
        let Some(report) = &self.model.report else {
            return target;
        };
        ui.add_space(4.);
        ui.columns(2, |cols| {
            p.card().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("En sık tekrarlananlar", 16.));
                if self.model.repeated.is_empty() {
                    ui.colored_label(p.muted, "Bu görünümde tekrarlanan olay yok.");
                }
                for (name, n) in &self.model.repeated {
                    ui.horizontal(|ui| {
                        ui.label(bold(format!("×{n}"), 14.).color(p.accent));
                        ui.add(Label::new(name).truncate()).on_hover_text(name);
                    });
                }
            });
            p.card().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("Öneriler", 16.));
                if report.tips.is_empty() {
                    ui.colored_label(p.muted, "İncelenen olaylar için özel bir öneri yok.");
                }
                for tip in &report.tips {
                    ui.label(tip);
                }
            });
        });
        ui.add_space(4.);
        p.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold("Bilgisayarın durumu", 17.));
            for line in &report.overview {
                ui.label(line);
            }
        });
        target
    }
}
fn summary(ui: &mut Ui, p: Palette, r: &Report, counts: &[usize; 5]) {
    let color = match r.score {
        Some(85..) => p.green,
        Some(60..) => p.accent,
        Some(_) => p.warn,
        None => p.muted,
    };
    let columns = if ui.available_width() < 650. { 2 } else { 4 };
    let labels = [
        "Kararlılık tahmini",
        "Kritik olay",
        "Sistem hatası",
        "Uygulama sorunu",
    ];
    let values = [
        r.score.map_or_else(|| "—".into(), |x| format!("{x} / 100")),
        counts[1].to_string(),
        counts[2].to_string(),
        (counts[3] + counts[4]).to_string(),
    ];
    let notes = [
        "Nasıl hesaplanır?",
        "Sistem günlüğü",
        "Kritik olaylar hariç",
        &format!("{} çökme · {} donma", counts[3], counts[4]),
    ];
    let colors = [color, p.warn, p.accent, p.purple];
    for group in 0..(4 / columns) {
        ui.columns(columns,|cols|for (j,col) in cols.iter_mut().enumerate(){
        let i=group*columns+j;
        p.card().inner_margin(13).show(col,|ui|{
            ui.set_width(ui.available_width());
            ui.label(bold(labels[i],14.));
            ui.label(bold(&values[i],25.).color(colors[i]));
            if i==0{ui.label(RichText::new(notes[0]).size(12.).color(p.accent)).on_hover_text("100 puandan günlük ortalama kesinti düşülür. Kritik olay 20, diğer sistem hatası 2, çökme veya donma 5 puandır. Filtreler puanı değiştirmez.");}
            else{ui.label(RichText::new(notes[i]).size(12.).color(p.muted));}
        });
    });
    }
}
fn table(ui: &mut Ui, p: Palette, m: &mut Model) {
    let Some(report) = &m.report else { return };
    let range = m.range();
    let total = m.matches.len();
    p.card().inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let narrow = ui.available_width() < 540.;
        let spacing = ui.spacing().item_spacing.x;
        let time = if narrow { 78. } else { 148. };
        let name = (ui.available_width() - time - 83. - 60. - 3. * spacing).max(40.);
        let row = |ui: &mut Ui, fields: [&str; 4], color: Color32, heading: bool| {
            ui.horizontal(|ui| {
                for (i, (value, width)) in
                    fields.into_iter().zip([time, 83., name, 60.]).enumerate()
                {
                    let text = if heading {
                        bold(value, 12.).color(p.muted)
                    } else if i == 1 {
                        bold(value, 14.).color(color)
                    } else {
                        RichText::new(value).color(if i == 2 { p.fg } else { p.muted })
                    };
                    ui.allocate_ui_with_layout(
                        vec2(width, 22.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_width(width);
                            ui.add(Label::new(text).truncate()).on_hover_text(value);
                        },
                    );
                }
            });
        };
        row(
            ui,
            ["ZAMAN", "TÜR", "UYGULAMA / KAYNAK", "NO."],
            p.muted,
            true,
        );
        ui.separator();
        for idx in &m.matches[range.clone()] {
            let event = &report.events[*idx];
            let k = category(&event.kind);
            let c = [p.muted, p.warn, p.accent, p.purple, p.purple][k];
            let short = if narrow {
                event.time.get(11..).unwrap_or(&event.time)
            } else {
                &event.time
            };
            let resp = ui.scope(|ui| {
                row(
                    ui,
                    [short, FILTERS[k], &event.name, &event.id.to_string()],
                    c,
                    false,
                )
            });
            if narrow {
                resp.response.on_hover_text(&event.time);
            }
        }
        if total == 0 {
            ui.colored_label(p.muted, "Bu görünümde gösterilecek kayıt yok.");
        }
        ui.separator();
    });
    ui.horizontal(|ui| {
        let first = if total == 0 { 0 } else { range.start + 1 };
        ui.colored_label(p.muted, format!("{first}–{} / {total} kayıt", range.end));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(range.end < total, Button::new("Sonraki"))
                .clicked()
            {
                m.advance(true)
            }
            if ui
                .add_enabled(range.start > 0, Button::new("Önceki"))
                .clicked()
            {
                m.advance(false)
            }
        });
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> String {
        let events = (0..19)
            .map(|i| Event {
                id: if i < 15 { 41 } else { 1002 },
                name: if i < 15 { "SİSTEM" } else { "Örnek.exe" }.into(),
                kind: if i == 0 {
                    "critical"
                } else if i < 15 {
                    "system"
                } else {
                    "hang"
                }
                .into(),
                time: "2026-12-11 09:00:01".into(),
            })
            .collect();
        serde_json::to_string(&Report {
            days: 7,
            captured: "12:00:00".into(),
            events,
            score: Some(80),
            overview: vec![],
            tips: vec![],
            errors: vec![],
            truncated: false,
        })
        .unwrap()
    }
    #[test]
    fn filters_are_local_and_preserve_score() {
        let mut view = Health::default();
        assert_eq!(view.request(), ["health", "--json", "--days", "7"]);
        view.receive(Ok(fixture()));
        let m = &mut view.model;
        assert_eq!(m.counts, [0, 1, 14, 0, 4]);
        assert_eq!(m.range(), 0..8);
        for _ in 0..5 {
            m.advance(true)
        }
        assert_eq!(m.range(), 16..19);
        m.advance(false);
        assert_eq!(m.range(), 8..16);
        m.filter(2, "sistem");
        assert_eq!(m.matches.len(), 15);
        assert_eq!(m.repeated[0].1, 15);
        assert_eq!(m.range(), 0..8);
        m.filter(1, "41");
        assert_eq!(m.matches, [0]);
        m.filter(4, "örNEK");
        assert_eq!(m.matches.len(), 4);
        m.filter(3, "");
        assert_eq!(m.range(), 0..0);
        assert_eq!(m.report.as_ref().unwrap().score, Some(80));
        assert!(!view.refresh);
    }
    #[test]
    fn invalid_or_stale_results_are_not_shown() {
        let mut view = Health {
            period: 2,
            ..Default::default()
        };
        view.receive(Ok(fixture()));
        assert!(view.error.is_some() && view.model.report.is_none());
        view.receive(Ok("not json".into()));
        assert!(view.error.is_some() && view.model.report.is_none());
    }
}
