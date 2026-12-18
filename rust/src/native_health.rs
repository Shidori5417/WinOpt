//! Read-only Windows event reports for the native UI.
use crate::{health_report::Report, jobs::Job};
use winopt_ui::{
    Rect,
    controls::{Control, Ui},
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Period {
    Day = 1,
    #[default]
    Week = 7,
    Month = 30,
}

impl Period {
    fn request(self) -> Vec<String> {
        vec![
            "health".into(),
            "--json".into(),
            "--days".into(),
            (self as u32).to_string(),
        ]
    }
}

const FILTERS: [(&str, &str); 5] = [
    ("", "Tümü"),
    ("critical", "Kritik"),
    ("system", "Sistem"),
    ("crash", "Çökme"),
    ("hang", "Donma"),
];

fn index_events(report: &Report, filter: usize, visible: &mut Vec<usize>) {
    visible.clear();
    let kind = FILTERS[filter].0;
    visible.extend(
        report
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| (kind.is_empty() || event.kind == kind).then_some(i)),
    );
}

#[derive(Default)]
pub(super) struct Health {
    period: Period,
    periods: [Control; 3],
    job: Option<Job>,
    report: Option<Report>,
    message: Option<&'static str>,
    notes: Vec<String>,
    events: bool,
    filter: usize,
    filters: [Control; FILTERS.len()],
    visible: Vec<usize>,
    page: usize,
    rows: usize,
    refresh: Control,
    tabs: [Control; 2],
    previous: Control,
    next: Control,
}

fn score(report: &Report) -> Option<u32> {
    report
        .score
        .filter(|&n| n <= 100 && !report.truncated && report.errors.is_empty())
}

fn summary(report: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    if report.truncated {
        lines.push("Her günlük için en yeni 1.000 kayıt incelendi.".into());
    }
    let mut counts = [0usize; 4];
    for event in &report.events {
        let index = match event.kind.as_str() {
            "critical" => 0,
            "system" => 1,
            "crash" => 2,
            "hang" => 3,
            _ => continue,
        };
        counts[index] += 1;
    }
    let [critical, system, crashes, hangs] = counts;
    lines.push(format!(
        "Kritik {critical}   •   Sistem {system}   •   Çökme {crashes}   •   Donma {hangs}"
    ));
    for text in report
        .errors
        .iter()
        .chain(&report.tips)
        .chain(&report.overview)
    {
        // Native labels are single-line. Keep long disk and OS details browsable.
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > 54 {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

impl Health {
    fn count(&self) -> usize {
        if self.events {
            self.visible.len()
        } else {
            self.notes.len()
        }
    }

    fn pages(&self) -> usize {
        self.count().div_ceil(self.rows.max(1)).max(1)
    }

    pub fn ids(&self) -> Vec<usize> {
        let mut ids = vec![10, 15, 16, 17];
        if self.report.is_some() {
            ids.extend([11, 12]);
            if self.events {
                ids.extend(18..18 + FILTERS.len());
            }
            if self.page > 0 {
                ids.push(13);
            }
            if self.page + 1 < self.pages() {
                ids.push(14);
            }
        }
        ids
    }

    fn receive(&mut self, result: crate::jobs::Report) {
        self.job = None;
        self.page = 0;
        self.report = None;
        self.notes.clear();
        self.visible.clear();
        match result {
            Err(_) => self.message = Some("Windows günlükleri alınamadı. Yeniden deneyin."),
            Ok(raw) => match serde_json::from_str::<Report>(&raw) {
                Ok(report) if report.days == self.period as u32 => {
                    self.notes = summary(&report);
                    index_events(&report, self.filter, &mut self.visible);
                    self.report = Some(report);
                    self.message = None;
                }
                _ => self.message = Some("Seçilen dönemin raporu okunamadı. Yeniden deneyin."),
            },
        }
    }

    fn start(&mut self) {
        // Disconnect the previous worker before starting the replacement.
        self.job = None;
        self.message = None;
        self.report = None;
        self.notes.clear();
        self.visible.clear();
        self.page = 0;
        let args = self.period.request();
        self.job = Some(Job::new(&Default::default(), args, false));
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) {
        let s = ui.style;
        if self.report.is_none() && self.job.is_none() && self.message.is_none() {
            self.start();
        }
        let busy = self.job.is_some();
        ui.canvas.label(
            [l, t, r - 134., t + 44.],
            "Sistem sağlığı",
            28.,
            true,
            s.text,
        );
        if ui.button(
            &mut self.refresh,
            10,
            [r - 118., t + 3., r, t + 43.],
            if busy { "Durdur" } else { "Yenile" },
        ) || (!busy && ui.input.key == Some(116))
        {
            if busy {
                // Dropping a read-only job cancels it and disconnects late responses.
                self.job = None;
                self.message = Some("Tarama durduruldu.");
            } else {
                self.start();
            }
            ui.canvas.request_repaint_after(1);
        }
        for (n, (period, label)) in [
            (Period::Day, "1 gün"),
            (Period::Week, "7 gün"),
            (Period::Month, "30 gün"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = r - 248. + n as f32 * 84.;
            if ui.menu_item(
                &mut self.periods[n],
                15 + n,
                [x, t + 93., x + 80., t + 131.],
                label,
                self.period == period,
            ) && self.period != period
            {
                self.period = period;
                self.start();
                ui.canvas.request_repaint_after(1);
            }
        }
        if let Some(result) = self.job.as_ref().and_then(Job::poll) {
            self.receive(result);
            ui.canvas.request_repaint_after(1);
        }
        if self.job.is_some() {
            ui.canvas.request_repaint_after(150);
        }
        let Some(report) = &self.report else {
            ui.canvas.label(
                [l, t + 55., r, t + 98.],
                self.message
                    .unwrap_or("Seçilen dönemin Windows günlükleri okunuyor…"),
                16.,
                false,
                s.muted,
            );
            return;
        };
        let rating = match score(report) {
            Some(n) => format!("Kararlılık tahmini   {n}/100"),
            None => "Kısmi rapor   •   Puan yok".into(),
        };
        ui.canvas
            .label([l, t + 49., r - 204., t + 84.], rating, 17., true, s.text);
        ui.canvas.label(
            [r - 192., t + 49., r, t + 84.],
            format!("Son {} gün   •   {}", report.days, report.captured),
            14.,
            false,
            s.muted,
        );
        for (n, name) in ["Özet".into(), format!("Olaylar ({})", report.events.len())]
            .iter()
            .enumerate()
        {
            let x = l + n as f32 * 86.;
            if ui.menu_item(
                &mut self.tabs[n],
                11 + n,
                [x, t + 93., x + if n == 0 { 78. } else { 148. }, t + 131.],
                name,
                self.events == (n == 1),
            ) {
                self.events = n == 1;
                self.page = 0;
                ui.canvas.request_repaint_after(1);
            }
        }
        let mut top = t + 144.;
        if self.events {
            let width = (r - l + 4.) / FILTERS.len() as f32;
            for (n, &(_, label)) in FILTERS.iter().enumerate() {
                let x = l + n as f32 * width;
                if ui.menu_item(
                    &mut self.filters[n],
                    18 + n,
                    [x, top, x + width - 4., top + 36.],
                    label,
                    self.filter == n,
                ) && n != self.filter
                {
                    self.filter = n;
                    self.page = 0;
                    index_events(report, n, &mut self.visible);
                    ui.canvas.request_repaint_after(1);
                }
            }
            top += 46.;
        }
        let end = b - 55.;
        let height = if self.events { 54. } else { 34. };
        self.rows = (((end - top - 10.) / height) as usize).max(1);
        let pages = self.pages();
        self.page = self.page.min(pages - 1);
        if ui.input.key == Some(37) {
            self.page = self.page.saturating_sub(1);
        } else if ui.input.key == Some(39) {
            self.page = (self.page + 1).min(pages - 1);
        }
        if self.page > 0
            && ui.button(
                &mut self.previous,
                13,
                [r - 232., b - 40., r - 122., b],
                "Önceki",
            )
        {
            self.page -= 1;
            ui.canvas.request_repaint_after(1);
        }
        if self.page + 1 < pages
            && ui.button(&mut self.next, 14, [r - 110., b - 40., r, b], "Sonraki")
        {
            self.page += 1;
            ui.canvas.request_repaint_after(1);
        }
        let mut page_label = format!("Sayfa {} / {}", self.page + 1, pages);
        if self.events {
            page_label.push_str(&format!("   •   {} olay", self.visible.len()));
        }
        ui.canvas
            .label([l, b - 40., r - 240., b], page_label, 14., false, s.muted);
        ui.canvas.rounded_rect([l, top, r, end], 12., s.surface);
        if self.events && self.visible.is_empty() {
            let label = if self.filter != 0 {
                "Okunan kayıtlarda bu türde olay bulunmadı."
            } else if score(report).is_some() {
                "Seçilen dönemde hata kaydı bulunmadı."
            } else {
                "Eksik günlüklerde gösterilecek olay yok."
            };
            ui.canvas.label(
                [l + 16., top + 8., r - 16., top + 54.],
                label,
                15.,
                false,
                s.muted,
            );
        }
        let start = self.page * self.rows;
        for (i, index) in (start..self.count()).take(self.rows).enumerate() {
            let y = top + 5. + i as f32 * height;
            if self.events {
                let event = &report.events[self.visible[index]];
                let kind = match event.kind.as_str() {
                    "critical" => "Kritik",
                    "system" => "Sistem",
                    "crash" => "Çökme",
                    "hang" => "Donma",
                    _ => "Diğer",
                };
                ui.canvas.label(
                    [l + 16., y, r - 16., y + 27.],
                    format!("{kind}   •   {}", event.name),
                    15.,
                    true,
                    s.text,
                );
                ui.canvas.label(
                    [l + 16., y + 25., r - 16., y + 49.],
                    format!("{}   •   Olay kimliği {}", event.time, event.id),
                    14.,
                    false,
                    s.muted,
                );
                if i + 1 < self.rows && index + 1 < self.visible.len() {
                    ui.canvas
                        .line([l + 16., y + 53.], [r - 16., y + 53.], 1., s.edge);
                }
            } else {
                ui.canvas.label(
                    [l + 16., y, r - 16., y + height],
                    &self.notes[index],
                    15.,
                    false,
                    s.text,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Report {
        Report {
            days: 7,
            captured: "11:00:00".into(),
            score: Some(92),
            truncated: false,
            errors: vec![],
            overview: vec!["Windows 11".into()],
            tips: vec![],
            events: (0..4)
                .map(|id| crate::health_report::Event {
                    time: String::new(),
                    kind: "hang".into(),
                    name: "Deneme".into(),
                    id,
                })
                .collect(),
        }
    }

    #[test]
    fn incomplete_logs_never_show_a_misleading_score() {
        let mut r = sample();
        assert_eq!(score(&r), Some(92));
        r.truncated = true;
        assert_eq!(score(&r), None);
        assert!(summary(&r)[0].contains("1.000"));
        r.truncated = false;
        r.errors.push("Günlük okunamadı.".into());
        assert_eq!(score(&r), None);
        assert!(summary(&r).contains(&r.errors[0]));
    }

    #[test]
    fn pagination_and_invalid_refresh_do_not_reuse_stale_data() {
        let mut h = Health {
            rows: 3,
            events: true,
            ..Default::default()
        };
        let mut r = sample();
        h.receive(Ok(serde_json::to_string(&r).unwrap()));
        assert_eq!(h.pages(), 2);
        assert_eq!(h.ids(), [10, 15, 16, 17, 11, 12, 18, 19, 20, 21, 22, 14]);
        h.page = 1;
        assert_eq!(h.ids(), [10, 15, 16, 17, 11, 12, 18, 19, 20, 21, 22, 13]);
        r.days = 1;
        h.receive(Ok(serde_json::to_string(&r).unwrap()));
        assert_eq!(h.ids(), [10, 15, 16, 17]);
        assert!(h.report.is_none() && h.notes.is_empty() && h.message.is_some());
        h.receive(Err("raw command output".into()));
        assert!(!h.message.unwrap().contains("raw"));
    }

    #[test]
    fn event_filters_preserve_order_and_refresh_without_reusing_stale_indices() {
        let mut r = sample();
        r.events[0].kind = "unknown".into();
        r.events[2].kind = "system".into();
        let mut h = Health {
            events: true,
            rows: 1,
            filter: 4,
            ..Default::default()
        };
        h.receive(Ok(serde_json::to_string(&r).unwrap()));
        assert_eq!(h.visible, [1, 3]);
        assert_eq!(h.pages(), 2);
        h.page = 1;
        r.events.truncate(1);
        h.receive(Ok(serde_json::to_string(&r).unwrap()));
        assert!(h.visible.is_empty());
        assert_eq!((h.page, h.pages()), (0, 1));
        index_events(&r, 0, &mut h.visible);
        assert_eq!(h.visible, [0]);
        h.receive(Err(String::new()));
        assert!(h.visible.is_empty());
    }

    #[test]
    fn period_changes_keep_the_selected_tab_and_reject_old_reports() {
        let mut h = Health {
            events: true,
            ..Default::default()
        };
        assert_eq!(h.period.request(), ["health", "--json", "--days", "7"]);
        let mut r = sample();
        for (period, days) in [(Period::Day, 1), (Period::Month, 30), (Period::Week, 7)] {
            h.period = period;
            assert_eq!(period.request()[3], days.to_string());
            h.page = 2;
            h.receive(Ok(serde_json::to_string(&r).unwrap()));
            assert!(h.report.is_none() && h.notes.is_empty());
            r.days = days;
            h.receive(Ok(serde_json::to_string(&r).unwrap()));
            assert_eq!(h.report.as_ref().unwrap().days, days);
            assert!(h.events && h.message.is_none());
            assert_eq!(h.page, 0);
        }
    }
}
