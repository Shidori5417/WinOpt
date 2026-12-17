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

#[derive(Default)]
pub(super) struct Hardware {
    job: Option<Job>,
    controls: [Control; 9],
    lines: [Vec<Line>; 8],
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
                text: title.into(),
                heading: true,
            });
            for field in fields.filter(|s| !s.is_empty()) {
                self.lines[i].push(Line {
                    text: field.into(),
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

    fn scroll(&mut self, key: Option<u32>, wheel: f32, visible: usize) {
        let end = self.lines[self.selected].len().saturating_sub(visible);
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
        self.scroll(key, ui.input.wheel, visible);
        let lines = &self.lines[self.selected];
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
        for (i, line) in lines.iter().skip(self.first).take(visible).enumerate() {
            let y = top + 6. + 32. * i as f32;
            if line.heading && i > 0 {
                ui.canvas.line([l + 16., y], [r - 16., y], 1., s.edge);
            }
            ui.canvas.label(
                [l + 16., y, r - 16., y + 32.],
                &line.text,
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
                    "{}–{} / {} satır   ·   ↑ ↓ kaydır   ·   ← → kategori",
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
                "← → kategori   ·   Seri numaraları ve cihaz kimlikleri sorgulanmaz.",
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
}
