//! Interactive timeline of measured frame durations. Reports come from the
//! same validated snapshots as the CLI, never from parsing localized labels.
use crate::{
    panels::save_path,
    reports::{self, CaptureTarget, Metrics, Report},
    theme::*,
};
use egui::*;
#[derive(Default)]
pub struct Frames {
    pub history_tab: bool,
    competitive: bool,
    pub refresh: bool,
    targets: Vec<CaptureTarget>,
    selected: Option<usize>,
    reports: Vec<Report>,
    current: usize,
    reference: Option<usize>,
    same_conditions: bool,
}
impl Frames {
    pub fn session(&mut self, ui: &mut Ui, p: Palette) -> Option<Vec<String>> {
        let mut command = None;
        ui.collapsing("Tek oturumluk oyun profili",|ui|{
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut self.competitive,false,"Oyun");
                ui.selectable_value(&mut self.competitive,true,"Rekabetçi oyun");
                if p.button(ui,"Oyun seç ve izle",true).clicked() && let Some(path)=crate::panels::pick_exe(){
                    let key=if self.competitive {"competitive"} else {"gaming"};
                    command=Some(vec!["games".into(),"--watch-once".into(),path,key.into(),"--yes".into()]);
                }
                if ui.button("Durum").clicked(){
                    command=Some(vec!["games".into(),"--status".into()]);
                }
                if ui.button("İzlemeyi durdur").clicked(){
                    command=Some(vec!["games".into(),"--stop".into(),"--yes".into()]);
                }
            });
            ui.colored_label(p.muted,"Oyun kendiliğinden açılmaz. İzleme bitince ayarlar geri alınır. Kayıtlı oyun profilleri korunur.");
        });
        command
    }
    pub fn load_targets(&mut self, raw: &str) -> Result<String, String> {
        let previous = self.selected.take().and_then(|i| self.targets.get(i));
        let targets: Vec<CaptureTarget> =
            serde_json::from_str(raw).map_err(|_| "İşlem listesi okunamadı.")?;
        self.selected = previous.and_then(|row| targets.iter().position(|new| new == row));
        self.targets = targets;
        Ok(if self.targets.is_empty() {
            "Açık oyun bulunamadı. Oyunu başlatıp listeyi yenileyin.".into()
        } else {
            format!("{} açık uygulama bulundu.", self.targets.len())
        })
    }
    fn selection(&self) -> Option<&CaptureTarget> {
        self.selected.and_then(|i| self.targets.get(i))
    }
    fn capture(&self) -> Option<(String, Vec<String>)> {
        let row = self.selection()?;
        Some((
            format!("{}  ·  PID {}  ·  30 saniye", row.name, row.pid),
            vec![
                "frames".into(),
                "--json".into(),
                "--capture".into(),
                row.pid.to_string(),
                "--started".into(),
                row.started.to_string(),
                "--yes".into(),
            ],
        ))
    }
    pub fn picker(&mut self, ui: &mut Ui, p: Palette) -> Option<(String, Vec<String>)> {
        let mut measure = false;
        ui.horizontal_wrapped(|ui| {
            let label = |row: &CaptureTarget| format!("{}  ·  {}", row.name, row.pid);
            ComboBox::from_id_salt("frame-process")
                .width((ui.available_width() - 214.).clamp(140., 290.))
                .truncate()
                .selected_text(
                    self.selection()
                        .map(label)
                        .unwrap_or_else(|| "Çalışan oyun seçin".into()),
                )
                .show_ui(ui, |ui| {
                    for (i, row) in self.targets.iter().enumerate() {
                        ui.selectable_value(&mut self.selected, Some(i), label(row));
                    }
                    if self.targets.is_empty() {
                        ui.label("Listeyi yenileyin.");
                    }
                });
            if p.button(ui, "Listeyi yenile", false).clicked() {
                self.refresh = true;
            }
            measure = ui
                .add_enabled_ui(self.selection().is_some(), |ui| {
                    p.button(ui, "30 sn ölç", true)
                })
                .inner
                .clicked();
        });
        if measure { self.capture() } else { None }
    }
    pub fn load(&mut self, output: &str) -> Result<String, String> {
        let rows = reports::read_reports(output.as_bytes())?;
        let count = rows.len();
        self.reports = rows;
        self.choose(0);
        if count == 0 {
            Ok("Henüz ölçüm yok. Canlı ölçüm başlatın veya bir CSV dosyası seçin.".into())
        } else {
            Ok(format!("{count} ölçüm hazır."))
        }
    }
    fn choose(&mut self, index: usize) {
        self.same_conditions = false;
        self.current = index;
        self.reference = self.reports.get(index).and_then(|r| {
            self.reports
                .iter()
                .enumerate()
                .filter(|(j, other)| *j != index && r.metrics.matches(&other.metrics))
                .min_by_key(|(j, _)| (*j < index, j.abs_diff(index)))
                .map(|(j, _)| j)
        });
    }
    fn label(&self, i: usize) -> String {
        let r = &self.reports[i];
        format!(
            "{}  ·  {}  ·  {:.1} FPS",
            r.metrics.source,
            r.label(),
            r.metrics.fps
        )
    }
    fn text(&self) -> Option<String> {
        let report = self.reports.get(self.current)?;
        if let Some(reference) = self.reference {
            reports::comparison(
                &self.reports,
                Some(&format!("{},{}", self.current + 1, reference + 1)),
            )
            .ok()
        } else {
            Some(reports::render(report, None))
        }
    }
    pub fn summary(&self, ui: &mut Ui, p: Palette) {
        let Some(report) = self.reports.get(self.current) else {
            return;
        };
        let m = &report.metrics;
        let prior = self
            .reference
            .and_then(|j| self.reports.get(j))
            .map(|r| &r.metrics);
        p.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(Label::new(bold(self.label(self.current), 14.).color(p.accent)).truncate());
            ui.columns(3, |cols| {
                for (col, (title, value, old, unit, lower)) in cols.iter_mut().zip([
                    ("Ortalama", m.fps, prior.map(|x| x.fps), "FPS", false),
                    ("%1 düşük", m.low, prior.map(|x| x.low), "FPS", false),
                    ("P99 kare süresi", m.p99, prior.map(|x| x.p99), "ms", true),
                ]) {
                    col.colored_label(p.muted, title);
                    col.label(bold(format!("{value:.2} {unit}").replace('.', ","), 22.));
                    if let Some(base) = old {
                        let diff = value - base;
                        let c = if diff.abs() < 0.005 {
                            p.muted
                        } else if (diff < 0.) == lower {
                            p.green
                        } else {
                            p.warn
                        };
                        col.colored_label(c, format!("{diff:+.2} {unit}").replace('.', ","));
                    }
                }
            });
        });
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, idle: bool) -> Option<(String, String)> {
        if self.reports.is_empty() {
            return None;
        }
        let mut save = None;
        p.card().show(ui,|ui|{
            ui.set_width(ui.available_width());
            let mut selected=self.current;
            ui.horizontal_wrapped(|ui|{
                ui.label(bold("Ölçüm",15.));
                ComboBox::from_id_salt("report").width(380.).selected_text(self.label(selected)).show_ui(ui,|ui|{
                    for j in 0..self.reports.len(){ui.selectable_value(&mut selected,j,self.label(j));}
                });
                if idle&&p.button(ui,"Raporu kaydet",false).clicked()&&let Some(path)=save_path("txt")&&let Some(body)=self.text(){save=Some((path,body))}
            });
            if selected!=self.current{self.choose(selected)}
            let m=&self.reports[self.current].metrics;
            let mut reference=self.reference;
            ui.horizontal_wrapped(|ui|{
                ui.label(bold("Referans",15.).color(p.purple));
                ComboBox::from_id_salt("reference").width(375.).selected_text(reference.map_or("Karşılaştırma yok".into(),|j|self.label(j))).show_ui(ui,|ui|{
                    ui.selectable_value(&mut reference,None,"Karşılaştırma yok");
                    for (j,r) in self.reports.iter().enumerate(){
                        if j!=self.current&&m.matches(&r.metrics){ui.selectable_value(&mut reference,Some(j),self.label(j));}
                    }
                });
            });
            self.reference=reference;
            if reference.is_some(){ui.colored_label(p.warn,"Yalnızca kaynak adı eşleşti. Sahne, çözünürlük ve grafik ayarlarını kontrol edin.");}
            ui.collapsing("Tekrarlı ölçümler · 3 + 3",|ui|{
                let rows=repeats(&self.reports,self.current);
                ui.label("Seçili kayıttan geriye doğru aynı kaynak ve kayıt türündeki altı ölçüm kullanılır. Tekli referans bu hesabı etkilemez.");
                if rows.len()<6 {
                    ui.colored_label(p.muted,format!("{} / 6 kayıt bulundu. En yeni ölçümü seçin veya aynı koşullarda yeni ölçüm alın.",rows.len()));
                    return;
                }
                for (title,group) in [("Önce",&rows[3..]),("Sonra",&rows[..3])]{
                    ui.label(bold(title,14.));
                    for row in group.iter().rev(){
                        ui.label(format!("{}   ·   {:.1} FPS   ·   %1 düşük {:.1} FPS   ·   P99 {:.2} ms",row.label(),row.metrics.fps,row.metrics.low,row.metrics.p99));
                    }
                }
                ui.checkbox(&mut self.same_conditions,"Altı kayıtta da sahne, çözünürlük ve grafik ayarları aynı.");
                if self.same_conditions && let Some(result)=repeat_report(&rows){
                    ui.label(bold("Üçer koşunun medyanları",15.));
                    ui.label(&result);
                    ui.colored_label(p.muted,"İki grubun ölçüm aralıkları kesiştiğinde sonuç belirsizdir. Farkın nedeni bu ölçümlerle belirlenemez.");
                    if idle && p.button(ui,"Seri raporunu kaydet",false).clicked() && let Some(path)=save_path("txt"){
                        let mut body=format!("{} • Önce ve sonra (üçer koşunun medyanları)\n{result}\nAynı sahne, çözünürlük ve grafik ayarları kullanıcı tarafından doğrulandı. Kesişen aralıklar belirsiz kabul edilir.\n",m.source);
                        for (i,row) in rows.iter().rev().enumerate(){
                            body.push_str(&format!("\n{} • {}\n{}\n",if i<3{"Önce"}else{"Sonra"},row.label(),row.metrics.summary(None)));
                        }
                        save=Some((path,body));
                    }
                }
            });
            let prior=reference.map(|j|&self.reports[j].metrics);
            ui.separator();
            ui.add_space(5.);
            timeline(ui,p,m,prior);
            ui.horizontal_wrapped(|ui|{
                ui.colored_label(p.accent,format!("{} kare aralığı",m.count));
                ui.colored_label(p.warn,format!("{} olası takılma",m.spikes));
                ui.colored_label(p.muted,format!("Eşik {:.2} ms   ·   Ortalama {:.2} ms",m.threshold,m.mean));
            });
            ui.small("İlk kareden son kareye 60 bölümün en uzun kare süresi. Aynı sahneyi ve ayarları karşılaştırın.");
        });
        save
    }
}
fn repeats(rows: &[Report], index: usize) -> Vec<&Report> {
    let Some(base) = rows.get(index) else {
        return Vec::new();
    };
    let mut group = Vec::new();
    for row in &rows[index..] {
        if row.imported == base.imported
            && base.metrics.matches(&row.metrics)
            && !group.iter().any(|other: &&Report| other.time == row.time)
        {
            group.push(row);
            if group.len() == 6 {
                break;
            }
        }
    }
    group
}
fn repeat_line(name: &str, unit: &str, lower: bool, values: [f64; 6]) -> String {
    let mut recent = [values[0], values[1], values[2]];
    let mut old = [values[3], values[4], values[5]];
    recent.sort_by(f64::total_cmp);
    old.sort_by(f64::total_cmp);
    let delta = recent[1] - old[1];
    let outcome = if delta.abs() < 0.005 || (recent[0] <= old[2] && old[0] <= recent[2]) {
        "Belirsiz"
    } else if (delta < 0.) == lower {
        "İyileşme"
    } else {
        "Gerileme"
    };
    format!(
        "{name}   {:.2} → {:.2} {unit}   ({delta:+.2})   ·   {outcome}",
        old[1], recent[1]
    )
}
fn repeat_report(rows: &[&Report]) -> Option<String> {
    let group: [&Report; 6] = rows.try_into().ok()?;
    Some(
        [
            repeat_line("Ortalama", "FPS", false, group.map(|r| r.metrics.fps)),
            repeat_line("%1 düşük", "FPS", false, group.map(|r| r.metrics.low)),
            repeat_line("P99", "ms", true, group.map(|r| r.metrics.p99)),
        ]
        .join("\n"),
    )
}
fn timeline(ui: &mut Ui, p: Palette, m: &Metrics, prior: Option<&Metrics>) {
    let (full, hover) = ui.allocate_exact_size(vec2(ui.available_width(), 170.), Sense::hover());
    let painter = ui.painter();
    let r = Rect::from_min_max(full.min + vec2(66., 10.), full.max - vec2(8., 10.));
    let max = m
        .peaks
        .iter()
        .chain(prior.into_iter().flat_map(|b| b.peaks.iter()))
        .copied()
        .fold(1., f64::max)
        * 1.06;
    let pt = |i: usize, value: f64| {
        pos2(
            r.left() + r.width() * i as f32 / (reports::BUCKETS - 1) as f32,
            r.bottom() - r.height() * (value / max) as f32,
        )
    };
    for i in 0..=4 {
        let ms = max * i as f64 / 4.;
        let y = pt(0, ms).y;
        painter.hline(r.x_range(), y, Stroke::new(1_f32, p.border));
        painter.text(
            pos2(r.left() - 8., y),
            Align2::RIGHT_CENTER,
            format!("{ms:.1}"),
            FontId::proportional(12.),
            p.muted,
        );
    }
    if max >= m.threshold {
        painter.hline(
            r.x_range(),
            pt(0, m.threshold).y,
            Stroke::new(1_f32, p.warn),
        );
    }
    for (sample, c) in [(prior, p.purple), (Some(m), p.accent)] {
        if let Some(sample) = sample {
            let points = sample
                .peaks
                .iter()
                .enumerate()
                .map(|(j, v)| pt(j, *v))
                .collect();
            painter.add(Shape::line(points, Stroke::new(2_f32, c)));
        }
    }
    for (i, &v) in m.peaks.iter().enumerate() {
        if v > m.threshold {
            painter.circle_filled(pt(i, v), 3., p.warn);
        }
    }
    if let Some(at) = hover.hover_pos().filter(|a| r.contains(*a)) {
        let j = (((at.x - r.left()) / r.width()) * (reports::BUCKETS - 1) as f32).round() as usize;
        let point = pt(j, m.peaks[j]);
        painter.vline(point.x, r.y_range(), Stroke::new(1_f32, p.muted));
        painter.circle_filled(point, 4., p.accent);
        let mut hint = format!("Bölüm {} • {:.2} ms", j + 1, m.peaks[j]);
        if let Some(other) = prior {
            hint.push_str(&format!("\nReferans {:.2} ms", other.peaks[j]));
        }
        hover.on_hover_text(hint);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshed_picker_tracks_identity_instead_of_row_or_pid() {
        let mut frames = Frames::default();
        let game = serde_json::json!({"name":"Örnek.exe","pid":31,"started":134550000000000001u64});
        let other = serde_json::json!({"name":"A.exe","pid":15,"started":42});
        frames
            .load_targets(&serde_json::json!([game]).to_string())
            .unwrap();
        assert!(frames.capture().is_none());
        frames.selected = Some(0);
        frames
            .load_targets(&serde_json::json!([other, game]).to_string())
            .unwrap();
        let (title, args) = frames.capture().unwrap();
        assert!(title.contains("Örnek.exe"));
        assert_eq!(
            args,
            [
                "frames",
                "--json",
                "--capture",
                "31",
                "--started",
                "134550000000000001",
                "--yes"
            ]
        );
        frames
            .load_targets(r#"[{"name":"Örnek.exe","pid":31,"started":134550000000000002}]"#)
            .unwrap();
        assert!(frames.capture().is_none());
    }
    fn record(name: &str, fps: f64) -> serde_json::Value {
        serde_json::json!({"Time":"2026-12-12T10:00:00Z","Imported":true,"Metrics":{"Source":name,"Count":240,"Fps":fps,"Low":40.,"Mean":16.,"P99":23.,"Peaks":vec![23.;60],"Spikes":0,"Threshold":50.}})
    }
    #[test]
    fn repeats_require_distinct_matching_records_and_reset_confirmation() {
        let mut rows: Vec<_> = (0..8)
            .map(|i| {
                let mut r = record("game.exe", if i < 3 { 70. } else { 60. });
                r["Time"] = format!("2026-12-12T10:00:0{}Z", 8 - i).into();
                r
            })
            .collect();
        rows[6]["Imported"] = false.into();
        rows[7] = record("other.exe", 80.);
        rows.insert(1, rows[0].clone());
        let mut frames = Frames::default();
        frames.load(&serde_json::to_string(&rows).unwrap()).unwrap();
        let group = repeats(&frames.reports, 0);
        assert_eq!(group.len(), 6);
        assert!(repeat_report(&group).unwrap().contains("İyileşme"));
        assert!(repeat_report(&repeats(&frames.reports, 2)).is_none());
        frames.same_conditions = true;
        frames.choose(1);
        assert!(!frames.same_conditions);
    }
    #[test]
    fn repeat_direction_and_overlap() {
        assert!(repeat_line("P99", "ms", true, [10., 11., 9., 21., 20., 22.]).contains("İyileşme"));
        assert!(
            repeat_line("FPS", "FPS", false, [10., 11., 9., 21., 20., 22.]).contains("Gerileme")
        );
        assert!(
            repeat_line("FPS", "FPS", false, [10., 11., 20., 21., 20., 22.]).contains("Belirsiz")
        );
    }
    #[test]
    fn comparisons_follow_the_selected_game() {
        let input = serde_json::json!([
            record("game.exe", 70.),
            record("other.exe", 62.),
            record("GAME.exe", 60.)
        ]);
        let mut frames = Frames::default();
        frames.load(&input.to_string()).unwrap();
        assert_eq!(frames.reference, Some(2));
        assert!(frames.text().unwrap().contains("+10.0 FPS"));
        frames.choose(1);
        assert_eq!(frames.reference, None);
        assert!(!frames.text().unwrap().contains("Referans"));
        frames.choose(2);
        assert_eq!(frames.reference, Some(0));
        assert!(frames.text().unwrap().contains("-10.0 FPS"));
        frames.load("[]").unwrap();
        assert!(frames.text().is_none());
    }
}
