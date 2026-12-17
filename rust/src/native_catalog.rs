//! Read-only Windows settings audit. Applying changes stays in the reviewed desktop flow.
use crate::{jobs::Job, pages::PAGES, panels, tweak_report::Row};
use winopt_ui::{
    Rect,
    controls::{Control, Ui},
};

const CATEGORIES: std::ops::Range<usize> = 2..8;

#[derive(Default)]
pub(super) struct Catalog {
    index: usize,
    controls: [Control; 7],
    source: Option<serde_json::Value>,
    job: Option<Job>,
    status: panels::State,
    first: usize,
    wheel: f32,
    filter: usize,
    groups: [Vec<usize>; 3],
    done: usize,
    review_opened: bool,
}

fn state(row: &Row) -> &'static str {
    if row.error.is_some() || row.applied > row.total {
        "Okunamadı"
    } else if row.total == 0 {
        "Desteklenmiyor"
    } else if row.applied == row.total {
        "Uygulanmış"
    } else if row.applied == 0 {
        "Uygulanmamış"
    } else {
        "Kısmi"
    }
}

impl Catalog {
    pub fn ids(&self) -> Vec<usize> {
        vec![10, 11, 14, 15, 16, 12, 13]
    }

    fn reset_results(&mut self) {
        self.job = None;
        self.status = panels::State::default();
        self.first = 0;
        self.wheel = 0.;
        self.done = 0;
        for indices in &mut self.groups {
            indices.clear();
        }
    }

    // Rebuild on a completed audit only. Scrolling and hover never rescan the catalog.
    fn index_results(&mut self) {
        let Some(items) = self.source.as_ref().and_then(|v| v["tweaks"].as_array()) else {
            return;
        };
        let Some(rows) = &self.status.audit else {
            return;
        };
        for indices in &mut self.groups {
            indices.clear();
        }
        self.done = 0;
        for (idx, item) in items.iter().enumerate() {
            self.groups[0].push(idx);
            match item["id"].as_str().and_then(|id| rows.get(id)) {
                Some(row) if row.pending() => self.groups[1].push(idx),
                Some(row) if row.available() && row.applied == row.total => self.done += 1,
                Some(row) if row.error.is_none() && row.applied <= row.total => {}
                _ => self.groups[2].push(idx),
            }
        }
    }

    fn select(&mut self, filter: usize) {
        if self.filter != filter && filter < self.groups.len() {
            self.filter = filter;
            self.first = 0;
            self.wheel = 0.;
        }
    }

    fn start(&mut self, page: usize) {
        // Dropping a Job cancels its read-only process and disconnects late replies.
        self.reset_results();
        self.review_opened = false;
        self.source = panels::catalog(page);
        if self
            .source
            .as_ref()
            .and_then(|v| v["tweaks"].as_array())
            .is_none_or(Vec::is_empty)
        {
            self.status.audit_error = Some("Katalog açılamadı.".into());
            return;
        }
        let args = PAGES[page].actions[1]
            .1
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        self.job = Some(Job::new(&Default::default(), args, false));
    }

    fn scroll(&mut self, key: Option<u32>, wheel: f32, count: usize, visible: usize) {
        let end = count.saturating_sub(visible);
        self.wheel += wheel;
        let lines = self.wheel.trunc() as isize;
        self.wheel -= lines as f32;
        self.first = match key {
            Some(0x24) => 0,
            Some(0x23) => end,
            Some(0x26) => self.first.saturating_sub(1),
            Some(0x28) => self.first.saturating_add(1),
            Some(0x21) => self.first.saturating_sub(visible),
            Some(0x22) => self.first.saturating_add(visible),
            _ => self.first.saturating_add_signed(lines.saturating_mul(-3)),
        }
        .min(end);
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) -> Option<usize> {
        let s = ui.style;
        let prev = ui.button(
            &mut self.controls[0],
            10,
            [r - 209., t + 3., r - 109., t + 41.],
            "Önceki",
        );
        let next = ui.button(
            &mut self.controls[1],
            11,
            [r - 99., t + 3., r, t + 41.],
            "Sonraki",
        );
        let refresh = ui.button(
            &mut self.controls[2],
            12,
            [l, b - 41., l + 102., b - 3.],
            "Yenile",
        );
        let manage = ui.button(
            &mut self.controls[3],
            13,
            [r - 163., b - 41., r, b - 3.],
            "Ayarları yönet",
        );
        let n = CATEGORIES.len();
        let old = self.index;
        if prev || ui.input.key == Some(0x25) {
            self.index = (old + n - 1) % n;
        } else if next || ui.input.key == Some(0x27) {
            self.index = (old + 1) % n;
        }
        let page = CATEGORIES.start + self.index;
        if manage {
            self.reset_results();
            self.review_opened = true;
        } else if old != self.index
            || refresh
            || (ui.input.key == Some(0x74) && self.job.is_none())
            || (!self.review_opened && self.source.is_none() && self.status.audit_error.is_none())
        {
            self.start(page);
        }
        ui.canvas.label(
            [l, t, r - 219., t + 45.],
            PAGES[page].name,
            26.,
            true,
            s.text,
        );
        if let Some(result) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            if let Some(source) = self.source.as_ref() {
                self.status.receive_audit(source, result);
                self.index_results();
            }
        }
        if self.job.is_some() {
            ui.canvas.request_repaint_after(80);
        }
        let width = (r - l + 10.) / 3.;
        for (idx, label) in ["Tümü", "Eksikler", "Okunamadı"].into_iter().enumerate() {
            let x = l + width * idx as f32;
            let title = if self.status.audit.is_some() {
                format!("{label}  ({})", self.groups[idx].len())
            } else {
                label.into()
            };
            if ui.menu_item(
                &mut self.controls[idx + 4],
                idx + 14,
                [x, t + 84., x + width - 10., t + 122.],
                &title,
                self.filter == idx,
            ) {
                self.select(idx);
                ui.canvas.request_repaint_after(1);
            }
        }
        let top = t + 135.;
        let height = b - 56. - top;
        let visible = ((height / 44.).floor() as usize).max(1);
        let count = self.groups[self.filter].len();
        self.scroll(ui.input.key, ui.input.wheel, count, visible);
        let summary = if self.review_opened {
            "Değişikliklerden sonra Yenile ile tekrar denetleyin.".into()
        } else if self.status.audit.is_some() {
            let done = self.done;
            let pending = self.groups[1].len();
            let failed = self.groups[2].len();
            format!(
                "{done} uygulanmış   ·   {pending} eksik veya kısmi   ·   {} desteklenmiyor",
                self.groups[0].len().saturating_sub(done + pending + failed)
            )
        } else if self.status.audit_error.is_some() {
            "Denetim başarısız. Yeniden taramak için Yenile’yi seçin.".into()
        } else {
            "Windows ayarları denetleniyor…".into()
        };
        ui.canvas.label(
            [l, t + 46., r - 67., t + 79.],
            if self.status.audit.is_some() {
                summary.as_str()
            } else {
                "Denetim durumu"
            },
            14.,
            false,
            s.muted,
        );
        ui.canvas.label(
            [r - 59., t + 46., r, t + 79.],
            format!("{} / {n}", self.index + 1),
            14.,
            true,
            s.accent,
        );
        ui.canvas.rounded_rect([l, top, r, b - 56.], 11., s.surface);
        if count == 0 {
            let message = if self.status.audit.is_none() {
                summary.as_str()
            } else {
                "Bu filtreye uyan ayar yok."
            };
            ui.canvas.label(
                [l + 15., top, r - 15., b - 56.],
                message,
                15.,
                true,
                s.muted,
            );
        } else if let Some(items) = self.source.as_ref().and_then(|v| v["tweaks"].as_array()) {
            let step = height / visible as f32;
            for (idx, &index) in self.groups[self.filter]
                .iter()
                .skip(self.first)
                .take(visible)
                .enumerate()
            {
                let item = &items[index];
                let y = top + idx as f32 * step;
                if idx != 0 {
                    ui.canvas.line([l + 14., y], [r - 16., y], 1., s.edge);
                }
                let row = self
                    .status
                    .audit
                    .as_ref()
                    .and_then(|a| a.get(item["id"].as_str()?));
                let color = if row.is_some_and(|v| v.available() && v.applied == v.total) {
                    s.accent
                } else {
                    s.muted
                };
                ui.canvas.label(
                    [l + 15., y, r - 152., y + step],
                    item["title"].as_str().unwrap_or("Adsız ayar"),
                    14.,
                    false,
                    s.text,
                );
                ui.canvas.circle([r - 132., y + step * 0.5], 3., color);
                ui.canvas.label(
                    [r - 121., y, r - 9., y + step],
                    row.map_or("Okunamadı", state),
                    13.,
                    true,
                    color,
                );
            }
            if count > visible {
                let unit = height / count as f32;
                let y = top + self.first as f32 * unit;
                ui.canvas
                    .rounded_rect([r - 6., y, r - 2., y + visible as f32 * unit], 2., s.muted);
            }
        }
        let range = if self.status.audit.is_none() {
            String::new()
        } else if count == 0 {
            "0 ayar".into()
        } else {
            format!(
                "{}–{} / {count} ayar",
                self.first + 1,
                (self.first + visible).min(count)
            )
        };
        ui.canvas.label(
            [l + 121., b - 41., r - 172., b - 3.],
            range,
            14.,
            false,
            s.muted,
        );
        manage.then_some(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_index_handles_missing_failed_pending_and_unsupported() {
        let mut c = Catalog {
            source: Some(
                serde_json::json!({"tweaks":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"d"},{"id":"e"},{"id":"f"}]}),
            ),
            ..Default::default()
        };
        let row = |total, applied, error| Row {
            total,
            applied,
            error,
            admin: false,
        };
        c.status.audit = Some(
            [
                ("a".into(), row(1, 1, None)),
                ("b".into(), row(2, 1, None)),
                ("c".into(), row(1, 1, Some("failed".into()))),
                ("d".into(), row(0, 0, None)),
                ("f".into(), row(1, 2, None)),
            ]
            .into_iter()
            .collect(),
        );
        c.index_results();
        assert_eq!(c.done, 1);
        assert_eq!(c.groups, [vec![0, 1, 2, 3, 4, 5], vec![1], vec![2, 4, 5]]);
        c.first = 5;
        c.wheel = 0.5;
        c.select(2);
        assert_eq!((c.first, c.wheel), (0, 0.));
        c.reset_results();
        assert!(c.status.audit.is_none() && c.groups.iter().all(Vec::is_empty));
        assert_eq!(c.done, 0);
    }
    #[test]
    fn incomplete_audit_has_no_successful_empty_filter() {
        let source = serde_json::json!({"tweaks":[{"id":"absent"}]});
        let mut c = Catalog::default();
        c.status.receive_audit(&source, Ok("{}".into()));
        c.source = Some(source);
        c.index_results();
        assert!(c.status.audit.is_none() && c.status.audit_error.is_some());
        assert_eq!(c.done, 0);
    }
    #[test]
    fn audit_actions_are_read_only() {
        for page in CATEGORIES {
            let args = PAGES[page].actions[1]
                .1
                .split_whitespace()
                .collect::<Vec<_>>();
            assert_eq!(args.len(), 4);
            assert_eq!(&args[..2], &["audit", "--catalog"]);
            assert_eq!(args[3], "--json");
        }
    }
    #[test]
    fn scrolling_accumulates_partial_wheel_and_clamps_after_resize() {
        let mut browser = Catalog::default();
        browser.scroll(None, -0.5, 22, 6);
        assert_eq!(browser.first, 0);
        browser.scroll(None, -0.5, 22, 6);
        assert_eq!(browser.first, 3);
        browser.scroll(Some(0x23), 0., 22, 6);
        assert_eq!(browser.first, 16);
        browser.scroll(None, 0., 22, 24);
        assert_eq!(browser.first, 0);
    }
    #[test]
    fn unavailable_is_never_reported_as_applied() {
        let mut row = Row {
            total: 0,
            applied: 0,
            admin: false,
            error: None,
        };
        assert_eq!(state(&row), "Desteklenmiyor");
        row.total = 2;
        assert_eq!(state(&row), "Uygulanmamış");
        row.applied = 1;
        assert_eq!(state(&row), "Kısmi");
        row.applied = 2;
        assert_eq!(state(&row), "Uygulanmış");
        row.error = Some("test".into());
        assert_eq!(state(&row), "Okunamadı");
    }
}
