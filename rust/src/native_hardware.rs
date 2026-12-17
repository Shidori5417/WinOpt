//! Read-only component inventory for the native renderer.
use crate::jobs::Job;
use winopt_ui::{
    Rect,
    controls::{Control, Ui},
};

// Same labels and ordering as inventory::hardware, independent of WMI row order.
const PARTS: [&str; 8] = [
    "Windows",
    "İşlemci",
    "Ekran kartı",
    "Bellek",
    "Anakart",
    "BIOS",
    "Fiziksel disk",
    "Ağ kartı",
];
type Item = (String, Vec<String>, bool);

struct Line {
    text: String,
    heading: bool,
}

struct Row {
    source: usize,
    bytes: std::ops::Range<usize>,
}

// Native labels are single-line. Allow extra room for bold and fallback glyphs.
fn wrap(source: usize, line: &Line, width: usize, rows: &mut Vec<Row>) {
    let em = if line.heading { 16. } else { 14. };
    let mut start = 0;
    while start < line.text.len() {
        let mut remaining = width as f32 / em;
        let mut end = start;
        let mut word_break = None;
        for c in line.text[start..].chars() {
            remaining -= match c {
                ' ' | '.' | ',' | ':' | 'i' | 'l' => 0.42,
                'M' | 'W' | 'm' | 'w' | '@' => 1.2,
                _ if c.is_ascii_digit() || c.is_ascii_lowercase() => 0.7,
                _ if c.is_ascii() => 0.95,
                _ => 1.25,
            };
            if remaining < 0. && end > start {
                end = word_break.unwrap_or(end);
                break;
            }
            end += c.len_utf8();
            if c.is_whitespace() {
                word_break = Some(end);
            }
        }
        rows.push(Row {
            source,
            bytes: start..end,
        });
        start = end;
    }
}

#[derive(Default)]
pub(super) struct Hardware {
    job: Option<Job>,
    controls: [Control; 9],
    lines: [Vec<Line>; 8],
    rows: Vec<Row>,
    width: Option<usize>,
    selected: usize,
    first: usize,
    wheel: f32,
    status: Option<String>,
}

impl Hardware {
    pub fn ids(&self) -> Vec<usize> {
        (10..=18).collect()
    }

    fn reset_scroll(&mut self) {
        self.rows.clear();
        self.width = None;
        self.first = 0;
        self.wheel = 0.;
    }

    fn start(&mut self) {
        self.reset_scroll();
        self.lines = Default::default();
        self.status = None;
        self.job = Some(Job::new(
            &Default::default(),
            vec!["hardware".into(), "--json".into()],
            false,
        ));
    }

    fn receive(&mut self, result: Result<String, String>) {
        self.reset_scroll();
        self.lines = Default::default();
        let Some(rows) = result
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Item>>(&s).ok())
        else {
            self.status = Some("Donanım okunamadı. F5 ile yeniden deneyin.".into());
            return;
        };
        let mut readable = [false; 8];
        for (name, fields, valid) in rows {
            let Some(i) = PARTS.iter().position(|part| *part == name) else {
                continue;
            };
            let mut fields = fields.iter().map(|s| s.trim());
            let title = fields.next().unwrap_or_default();
            if !valid || title.is_empty() {
                // Don't expose raw WMI errors or show empty records as detected devices.
                self.lines[i].push(Line {
                    text: if title == "Algılanmadı" {
                        "Algılanmadı"
                    } else {
                        "Okunamadı"
                    }
                    .into(),
                    heading: false,
                });
                continue;
            }
            readable[i] = true;
            self.lines[i].push(Line {
                text: title.replace(char::is_control, " "),
                heading: true,
            });
            for field in fields.filter(|s| !s.is_empty()) {
                self.lines[i].push(Line {
                    text: field.replace(char::is_control, " "),
                    heading: false,
                });
            }
        }
        let count = readable.into_iter().filter(|v| *v).count();
        self.status = Some(if count == 0 {
            "Bileşen bilgisi alınamadı. F5 ile yeniden deneyin.".into()
        } else {
            format!(
                "{count} / {} kategori okundu   ·   Son tarama {}",
                PARTS.len(),
                chrono::Local::now().format("%H:%M:%S")
            )
        });
    }

    fn select(&mut self, index: usize) {
        if index < PARTS.len() && index != self.selected {
            self.selected = index;
            self.reset_scroll();
        }
    }

    fn reflow(&mut self, width: usize) {
        if self.width == Some(width) {
            return;
        }
        let anchor = self
            .rows
            .get(self.first)
            .map(|row| (row.source, row.bytes.start));
        self.rows.clear();
        for (index, line) in self.lines[self.selected].iter().enumerate() {
            wrap(index, line, width, &mut self.rows);
        }
        self.width = Some(width);
        if let Some((index, byte)) = anchor {
            self.first = self
                .rows
                .iter()
                .position(|row| row.source == index && row.bytes.contains(&byte))
                .unwrap_or(0);
        }
    }

    fn scroll(&mut self, key: Option<u32>, wheel: f32, visible: usize) {
        let end = self.rows.len().saturating_sub(visible);
        self.wheel += wheel;
        let delta = self.wheel.trunc() as isize;
        self.wheel -= delta as f32;
        self.first = match key {
            Some(0x24) => 0,
            Some(0x23) => end,
            Some(0x26) => self.first.saturating_sub(1),
            Some(0x28) => self.first.saturating_add(1),
            Some(0x21) => self.first.saturating_sub(visible),
            Some(0x22) => self.first.saturating_add(visible),
            _ => self.first.saturating_add_signed(delta.saturating_mul(-3)),
        }
        .min(end);
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) {
        let s = ui.style;
        ui.canvas
            .label([l, t, r - 148., t + 45.], "Donanım", 28., true, s.text);
        let refresh = ui.button(
            &mut self.controls[0],
            10,
            [r - 133., t + 3., r, t + 41.],
            "Yenile  ·  F5",
        );
        let key = ui.input.key;
        if self.job.is_none() && (refresh || key == Some(0x74) || self.status.is_none()) {
            self.start();
        }
        if let Some(result) = self.job.as_ref().and_then(Job::poll) {
            self.job = None;
            self.receive(result);
        }
        if self.job.is_some() {
            ui.canvas.request_repaint_after(80);
        }
        ui.canvas.label(
            [l, t + 46., r, t + 77.],
            self.status.as_deref().unwrap_or("Donanım okunuyor…"),
            14.,
            false,
            s.muted,
        );
        let n = PARTS.len();
        match key {
            Some(0x25) => self.select((self.selected + n - 1) % n),
            Some(0x27) => self.select((self.selected + 1) % n),
            _ => {}
        }
        let step = (r - l + 8.) / 4.;
        for (i, name) in PARTS.iter().enumerate() {
            let x = l + (i % 4) as f32 * step;
            let y = t + 83. + (i / 4) as f32 * 46.;
            if ui.menu_item(
                &mut self.controls[i + 1],
                11 + i,
                [x, y, x + step - 8., y + 38.],
                name,
                self.selected == i,
            ) {
                self.select(i);
                ui.canvas.request_repaint_after(1);
            }
        }
        let top = t + 179.;
        let bottom = b - 40.;
        ui.canvas.rounded_rect([l, top, r, bottom], 11., s.surface);
        let height = bottom - top - 12.;
        let visible = ((height / 32.).floor() as usize).max(1);
        self.reflow((r - l - 36.) as usize);
        self.scroll(key, ui.input.wheel, visible);
        let lines = &self.rows;
        if lines.is_empty() {
            let message = if self.job.is_some() {
                "Taranıyor…"
            } else {
                "Bu kategori için veri yok."
            };
            ui.canvas.label(
                [l + 16., top, r - 16., bottom],
                message,
                15.,
                false,
                s.muted,
            );
        }
        for (i, row) in lines.iter().skip(self.first).take(visible).enumerate() {
            let line = &self.lines[self.selected][row.source];
            let y = top + 6. + 32. * i as f32;
            if line.heading && row.bytes.start == 0 && i > 0 {
                ui.canvas.line([l + 16., y], [r - 16., y], 1., s.edge);
            }
            ui.canvas.label(
                [l + 16., y, r - 16., y + 32.],
                &line.text[row.bytes.clone()],
                if line.heading { 16. } else { 14. },
                line.heading,
                if line.heading { s.text } else { s.muted },
            );
        }
        if lines.len() > visible {
            let unit = height / lines.len() as f32;
            let y = top + 6. + self.first as f32 * unit;
            ui.canvas
                .rounded_rect([r - 8., y, r - 4., y + visible as f32 * unit], 2., s.muted);
            ui.canvas.label(
                [l, bottom, r, b],
                format!(
                    "{}–{} / {} satır",
                    self.first + 1,
                    (self.first + visible).min(lines.len()),
                    lines.len()
                ),
                14.,
                false,
                s.muted,
            );
        } else {
            ui.canvas.label(
                [l, bottom, r, b],
                "Seri numaraları ve cihaz kimlikleri sorgulanmaz.",
                14.,
                false,
                s.muted,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_and_failed_results_never_reuse_old_details() {
        let mut h = Hardware::default();
        h.receive(Ok(r#"[["Bellek",["8 GiB","A"],true],["BIOS",["private WMI error"],false],["Bellek",["16 GiB","B"],true],["Anakart",[],true],["Other",["unknown"],true]]"#.into()));
        assert_eq!(h.lines[3].len(), 4);
        assert_eq!(h.lines[3][2].text, "16 GiB");
        assert_eq!(h.lines[5][0].text, "Okunamadı");
        assert_eq!(h.lines[4][0].text, "Okunamadı");
        assert!(h.lines[0].is_empty());
        assert!(h.status.as_deref().unwrap().starts_with("1 / 8"));
        for invalid in [Err("WMI".into()), Ok("[]".into()), Ok("bad json".into())] {
            h.receive(invalid);
            assert!(h.lines.iter().all(Vec::is_empty));
            assert!(h.status.as_deref().unwrap().contains("F5"));
        }
    }

    #[test]
    fn category_change_and_resize_clamp_keyboard_and_wheel_scroll() {
        let mut h = Hardware::default();
        h.receive(Ok(r#"[["Windows",["1","2","3","4","5","6"],true]]"#.into()));
        h.reflow(490);
        h.scroll(Some(0x23), 0., 2);
        assert_eq!(h.first, 4);
        h.scroll(Some(0x21), 0., 2);
        assert_eq!(h.first, 2);
        h.scroll(None, -0.5, 2);
        h.scroll(None, -0.5, 2);
        assert_eq!(h.first, 4);
        h.scroll(None, 0., 5);
        assert_eq!(h.first, 1);
        h.select(7);
        assert_eq!(h.first, 0);
        h.select(8);
        assert_eq!(h.selected, 7);
        assert_eq!(h.ids().len(), 9);
    }

    #[test]
    fn wrapping_preserves_utf8_and_unbroken_model_names() {
        let line = Line {
            text: format!("İşlemci üreticisi {}", "ÇĞşW".repeat(50)),
            heading: true,
        };
        for width in [0, 490, 740] {
            let mut rows = Vec::new();
            wrap(1, &line, width, &mut rows);
            assert!(rows.len() > 1);
            assert!(rows.iter().all(|r| !r.bytes.is_empty()));
            assert_eq!(
                rows.iter()
                    .map(|r| &line.text[r.bytes.clone()])
                    .collect::<String>(),
                line.text
            );
        }
    }

    #[test]
    fn resize_retains_top_field_and_category_changes_clear_layout() {
        let mut h = Hardware::default();
        h.lines[0].push(Line {
            text: "Geniş model ".repeat(24),
            heading: true,
        });
        h.lines[0].push(Line {
            text: "Windows".into(),
            heading: false,
        });
        h.reflow(490);
        h.scroll(Some(0x23), 0., 1);
        let narrow = h.first;
        h.reflow(950);
        assert!(h.first < narrow);
        assert_eq!(h.rows[h.first].source, 1);
        h.select(1);
        h.reflow(950);
        assert!(h.rows.is_empty());
        assert_eq!(h.first, 0);
    }
}
