//! Read-only profile recommendations. Only a validated key can leave this page.
use crate::{advice::Advice, jobs::Job, presets::PRESETS};
use winopt_ui::{
    Rect,
    controls::{Control, Ui, contains},
    motion::{Tween, mix},
};

const PURPOSES: [(&str, &str); 4] = [
    ("auto", "Otomatik"),
    ("oyun", "Oyun"),
    ("gelistirici", "Geliştirme"),
    ("gizlilik", "Gizlilik"),
];

#[derive(Default)]
pub(super) struct Profiles {
    purpose: usize,
    hover: [Tween; 4],
    analyze: Control,
    inspect: Control,
    job: Option<Job>,
    report: Option<Result<Advice, &'static str>>,
}

fn validate(raw: &str, purpose: &str) -> Result<Advice, &'static str> {
    let mut report: Advice = serde_json::from_str(raw).map_err(|_| "Analiz sonucu okunamadı.")?;
    let preset = PRESETS
        .iter()
        .find(|p| p.key == report.key)
        .filter(|p| {
            report.purpose == purpose
                && report
                    .pending
                    .iter()
                    .all(|entry| p.ids.contains(&entry.id.as_str()))
        })
        .ok_or("Sonuç seçilen amaç veya katalog ile eşleşmiyor.")?;
    report.title = preset.title.into();
    report.description = preset.description.into();
    Ok(report)
}

impl Profiles {
    pub fn ids(&self) -> Vec<usize> {
        let mut ids = vec![10, 11, 12, 13, 14];
        if matches!(self.report, Some(Ok(_))) {
            ids.push(15);
        }
        ids
    }

    fn clear(&mut self) {
        // Job::drop cancels read-only work, disconnecting any late result.
        self.job = None;
        self.report = None;
    }

    fn select(&mut self, n: usize) {
        if n != self.purpose && n < PURPOSES.len() {
            self.clear();
            self.purpose = n;
        }
    }

    fn chooser(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) {
        let style = ui.style;
        let width = (r - l) / 4.;
        ui.canvas.rounded_rect([l, t, r, b], 11., style.surface);
        for n in 0..PURPOSES.len() {
            let x = l + n as f32 * width;
            let rect = [x + 4., t + 4., x + width - 4., b - 4.];
            let focus = ui.focus.current() == Some(n + 10);
            if (contains(ui.input.press_origin, rect) && contains(ui.input.click, rect))
                || (focus && matches!(ui.input.key, Some(13 | 32)))
            {
                self.select(n);
            }
        }
        for (n, (_, label)) in PURPOSES.iter().enumerate() {
            let x = l + n as f32 * width;
            let rect = [x + 4., t + 4., x + width - 4., b - 4.];
            let focus = ui.focus.current() == Some(n + 10);
            let over = contains(ui.input.pointer, rect);
            let hover = ui.animate(&mut self.hover[n], u8::from(over) as f32, 0.12);
            if focus {
                ui.canvas
                    .rounded_rect([x + 2., t + 2., x + width - 2., b - 2.], 10., style.accent);
            }
            let selected = n == self.purpose;
            let color = mix(
                style.surface,
                style.accent,
                if selected { 0.16 } else { hover * 0.08 },
            );
            ui.canvas.rounded_rect(rect, 8., color);
            ui.canvas.label(
                [x + 16., t, x + width - 6., b],
                *label,
                15.,
                selected,
                if selected { style.accent } else { style.text },
            );
        }
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, _]: Rect) -> Option<String> {
        let s = ui.style;
        ui.canvas
            .label([l, t, r, t + 44.], "Profiller", 30., true, s.text);
        ui.canvas.label(
            [l, t + 45., r, t + 77.],
            "Bilgisayarınızı nasıl kullandığınıza göre bir profil bulun.",
            15.,
            false,
            s.muted,
        );
        self.chooser(ui, [l, t + 88., r, t + 140.]);
        let busy = self.job.is_some();
        if ui.button(
            &mut self.analyze,
            14,
            [l, t + 158., l + 115., t + 200.],
            if busy { "Durdur" } else { "Analiz et" },
        ) {
            self.clear();
            if !busy {
                let args = vec![
                    "analysis".into(),
                    PURPOSES[self.purpose].0.into(),
                    "--json".into(),
                ];
                // The native host polls the shared worker; egui has no window here.
                self.job = Some(Job::new(&eframe::egui::Context::default(), args, false));
            }
        }
        ui.canvas.label(
            [l + 131., t + 158., r, t + 200.],
            "Analiz sistem ayarlarını değiştirmez.",
            14.,
            false,
            s.muted,
        );
        let received = self.job.as_ref().and_then(Job::poll);
        let just_received = received.is_some();
        if let Some(result) = received {
            self.job = None;
            self.report = Some(
                result
                    .map_err(|_| "Analiz tamamlanamadı. Yeniden deneyin.")
                    .and_then(|raw| validate(&raw, PURPOSES[self.purpose].0)),
            );
        }
        if busy != self.job.is_some() {
            ui.canvas.request_repaint_after(16);
        }
        ui.canvas
            .rounded_rect([l, t + 221., r, t + 390.], 14., s.surface);
        let status = match &self.report {
            Some(Ok(report)) => {
                ui.canvas.label(
                    [l + 18., t + 233., r - 16., t + 270.],
                    format!("Önerilen profil   /   {}", report.title),
                    19.,
                    true,
                    s.accent,
                );
                ui.canvas.label(
                    [l + 18., t + 270., r - 16., t + 302.],
                    &report.description,
                    14.,
                    false,
                    s.text,
                );
                let counts = format!(
                    "{} öneri  ·  {} etkin  ·  {} uyumsuz  ·  {} okunamadı  ·  {} atlandı",
                    report.pending.len(),
                    report.active,
                    report.unsupported,
                    report.failed,
                    report.skipped
                );
                ui.canvas.label(
                    [l + 18., t + 302., r - 16., t + 330.],
                    counts,
                    14.,
                    false,
                    s.muted,
                );
                return ui
                    .button(
                        &mut self.inspect,
                        15,
                        [l + 18., t + 337., l + 157., t + 377.],
                        "Profili incele",
                    )
                    .then(|| report.key.clone())
                    .filter(|_| !just_received);
            }
            Some(Err(error)) => *error,
            None if self.job.is_some() => {
                ui.canvas.request_repaint_after(100);
                "Donanım ve mevcut ayarlar inceleniyor…"
            }
            None => "Bir kullanım amacı seçin ve analizi başlatın.",
        };
        ui.canvas.label(
            [l + 20., t + 275., r - 15., t + 334.],
            status,
            16.,
            true,
            s.muted,
        );
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_results_never_reach_inspection() {
        let mut a = Advice {
            purpose: "oyun".into(),
            key: "oyun".into(),
            ..Default::default()
        };
        let encode = |a: &Advice| serde_json::to_string(a).unwrap();
        assert!(validate(&encode(&a), "auto").is_err());
        assert!(validate("{}", "oyun").is_err());
        assert_eq!(validate(&encode(&a), "oyun").unwrap().title, "Oyun");
        a.key = "unknown".into();
        assert!(validate(&encode(&a), "oyun").is_err());
        a.key = "oyun".into();
        a.pending.push(crate::advice::Suggestion {
            id: "unrelated".into(),
            title: String::new(),
            description: String::new(),
            caution: String::new(),
            moderate: false,
            admin: false,
        });
        assert!(validate(&encode(&a), "oyun").is_err());
    }

    #[test]
    fn purpose_change_removes_previous_review_target() {
        let mut page = Profiles {
            report: Some(Ok(Advice::default())),
            ..Default::default()
        };
        assert!(page.ids().contains(&15));
        page.select(1);
        assert!(!page.ids().contains(&15));
        assert!(page.report.is_none());
    }
}
