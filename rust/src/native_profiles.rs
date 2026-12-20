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
    previous: Control,
    next: Control,
    detail: usize,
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
                && report.pending.len() <= p.ids.len()
                && [
                    report.active,
                    report.unsupported,
                    report.failed,
                    report.skipped,
                ]
                .into_iter()
                .all(|count| count <= p.ids.len())
                && report.pending.len()
                    + report.active
                    + report.unsupported
                    + report.failed
                    + report.skipped
                    == p.ids.len()
                && report.pending.iter().enumerate().all(|(i, entry)| {
                    p.ids.contains(&entry.id.as_str())
                        && !report.pending[..i].iter().any(|prior| prior.id == entry.id)
                })
        })
        .ok_or("Sonuç seçilen amaç veya katalog ile eşleşmiyor.")?;
    report.title = preset.title.into();
    report.description = preset.description.into();
    Ok(report)
}

// The counters partition the validated preset. Never claim success on partial reads.
fn guidance(report: &Advice, compact: bool) -> &'static str {
    if report.failed > 0 {
        if report.pending.is_empty() && report.active + report.skipped + report.unsupported == 0 {
            "Ayarlar okunamadı. Tekrar deneyin."
        } else {
            "Analiz eksik. Tekrar deneyin."
        }
    } else if report.skipped > 0 {
        if compact {
            "Risk veya izin nedeniyle atlandı."
        } else {
            "Bazı ayarlar risk düzeyi veya kullanıcı izni nedeniyle atlandı."
        }
    } else if report.unsupported > 0 {
        if compact {
            "Uyumsuz ayarlar kapsam dışı."
        } else {
            "Bu sistemin desteklemediği ayarlar önerilere dahil edilmedi."
        }
    } else if !report.pending.is_empty() {
        "Önerileri incelemek için İleri’ye basın."
    } else {
        "Profildeki tüm ayarlar zaten etkin."
    }
}

// DirectWrite clips unwrapped text. Reserve a full em for wide glyphs and
// mark shortened excerpts explicitly. The review opens the complete profile.
fn excerpt(text: &str, width: f32, size: f32) -> String {
    let mut left = width / size - 1.2;
    let mut result = String::new();
    for c in text.chars() {
        left -= match c {
            ' ' | '.' | ',' | 'i' | 'ı' | 'l' | 't' => 0.4,
            'a'..='z' | 'ç' | 'ğ' | 'ö' | 'ş' | 'ü' if !matches!(c, 'm' | 'w') => 0.68,
            _ => 1.1,
        };
        if left < 0. {
            result.push('…');
            break;
        }
        result.push(if c.is_control() { ' ' } else { c });
    }
    result
}

impl Profiles {
    pub fn ids(&self) -> Vec<usize> {
        let mut ids = vec![10, 11, 12, 13, 14];
        if let Some(Ok(report)) = &self.report {
            ids.push(15);
            if !report.pending.is_empty() {
                ids.extend([16, 17]);
            }
        }
        ids
    }

    fn clear(&mut self) {
        // Job::drop cancels read-only work, disconnecting any late result.
        self.job = None;
        self.report = None;
        self.detail = 0;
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
            [l, t + 42., r, t + 69.],
            "Bilgisayarınızı nasıl kullandığınıza göre bir profil bulun.",
            15.,
            false,
            s.muted,
        );
        self.chooser(ui, [l, t + 75., r, t + 121.]);
        let busy = self.job.is_some();
        if ui.button(
            &mut self.analyze,
            14,
            [l, t + 131., l + 115., t + 169.],
            if busy { "Durdur" } else { "Analiz et" },
        ) {
            self.clear();
            if !busy {
                let args = vec![
                    "analysis".into(),
                    PURPOSES[self.purpose].0.into(),
                    "--brief".into(),
                    "--json".into(),
                ];
                // The native host polls the shared worker; egui has no window here.
                self.job = Some(Job::new(&egui::Context::default(), args, false));
            }
        }
        ui.canvas.label(
            [l + 131., t + 131., r, t + 169.],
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
            .rounded_rect([l, t + 181., r, t + 390.], 14., s.surface);
        let status = match &self.report {
            Some(Ok(report)) => {
                let count = report.pending.len();
                if count > 0 && !just_received {
                    let back = ui.button(
                        &mut self.previous,
                        16,
                        [r - 211., t + 338., r - 109., t + 377.],
                        "Önceki",
                    );
                    let next = ui.button(
                        &mut self.next,
                        17,
                        [r - 99., t + 338., r - 16., t + 377.],
                        "İleri",
                    );
                    if back || ui.input.key == Some(0x25) {
                        self.detail = self.detail.checked_sub(1).unwrap_or(count);
                    } else if next || ui.input.key == Some(0x27) {
                        self.detail = (self.detail + 1) % (count + 1);
                    }
                }
                let x = l + 18.;
                let end = r - 16.;
                ui.canvas.label(
                    [
                        x,
                        t + 189.,
                        if report.sampled_at.is_empty() || end - x <= 350. {
                            end
                        } else if end - x > 510. {
                            end - 164.
                        } else {
                            end - 74.
                        },
                        t + 219.,
                    ],
                    if report.failed > 0 {
                        format!("Eksik analiz   /   {}", report.title)
                    } else {
                        format!("Önerilen profil   /   {}", report.title)
                    },
                    18.,
                    true,
                    s.accent,
                );
                if !report.sampled_at.is_empty() && end - x > 350. {
                    let stamp = if end - x > 510. {
                        &report.sampled_at
                    } else {
                        report.sampled_at.split_whitespace().last().unwrap_or("")
                    };
                    ui.canvas.label(
                        [
                            end - if end - x > 510. { 158. } else { 68. },
                            t + 189.,
                            end,
                            t + 219.,
                        ],
                        stamp,
                        13.,
                        false,
                        s.muted,
                    );
                }
                if let Some(item) = self
                    .detail
                    .checked_sub(1)
                    .and_then(|i| report.pending.get(i))
                {
                    let risk = if item.moderate {
                        "Orta risk"
                    } else {
                        "Düşük risk"
                    };
                    let access = if item.admin {
                        "Yönetici izni gerekir"
                    } else {
                        "Standart kullanıcı"
                    };
                    ui.canvas.label(
                        [x, t + 222., end, t + 247.],
                        format!(
                            "Öneri {} / {count}   ·   {risk}   ·   {access}",
                            self.detail
                        ),
                        14.,
                        true,
                        s.accent,
                    );
                    ui.canvas.label(
                        [x, t + 248., end, t + 275.],
                        excerpt(&item.title, end - x, 15.),
                        15.,
                        true,
                        s.text,
                    );
                    ui.canvas.label(
                        [x, t + 275., end, t + 300.],
                        excerpt(&item.description, end - x, 14.),
                        14.,
                        false,
                        s.muted,
                    );
                    if !item.caution.trim().is_empty() {
                        ui.canvas.label(
                            [x, t + 300., end, t + 325.],
                            excerpt(&format!("Dikkat · {}", item.caution), end - x, 14.),
                            14.,
                            true,
                            s.text,
                        );
                    }
                } else {
                    ui.canvas.label(
                        [x, t + 222., end, t + 249.],
                        excerpt(
                            if report.reason.is_empty() {
                                &report.description
                            } else {
                                &report.reason
                            },
                            end - x,
                            14.,
                        ),
                        14.,
                        false,
                        s.text,
                    );
                    ui.canvas.label(
                        [x, t + 251., end, t + 276.],
                        format!(
                            "{count} öneri   ·   {} etkin   ·   {} uyumsuz",
                            report.active, report.unsupported
                        ),
                        14.,
                        true,
                        s.text,
                    );
                    ui.canvas.label(
                        [x, t + 276., end, t + 301.],
                        if report.skipped_admin.checked_add(report.skipped_risk)
                            == Some(report.skipped)
                        {
                            format!(
                                "{} okunamadı   ·   Atlanan   {} risk   /   {} yetki",
                                report.failed, report.skipped_risk, report.skipped_admin
                            )
                        } else {
                            format!(
                                "{} okunamadı   ·   {} atlandı",
                                report.failed, report.skipped
                            )
                        },
                        14.,
                        report.failed > 0,
                        if report.failed > 0 { s.text } else { s.muted },
                    );
                    ui.canvas.label(
                        [x, t + 301., end, t + 326.],
                        guidance(report, end - x < 500.),
                        14.,
                        report.failed > 0,
                        if report.failed > 0 { s.accent } else { s.muted },
                    );
                }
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
                "Profil ayarları denetleniyor…"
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
            active: 3,
            ..Default::default()
        };
        let encode = |a: &Advice| serde_json::to_string(a).unwrap();
        assert!(validate(&encode(&a), "auto").is_err());
        assert!(validate("{}", "oyun").is_err());
        assert_eq!(validate(&encode(&a), "oyun").unwrap().title, "Oyun");
        a.active = 2;
        assert!(validate(&encode(&a), "oyun").is_err());
        a.failed = 2;
        assert!(validate(&encode(&a), "oyun").is_err());
        a.failed = usize::MAX;
        assert!(validate(&encode(&a), "oyun").is_err());
        a.failed = 0;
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
    fn partial_results_take_priority_over_success_and_fit_compact_layout() {
        let mut report = Advice {
            active: 3,
            ..Default::default()
        };
        assert!(guidance(&report, true).contains("zaten etkin"));
        report.active = 2;
        report.unsupported = 1;
        assert!(guidance(&report, false).contains("desteklemediği"));
        report.active = 1;
        report.skipped = 1;
        assert!(guidance(&report, false).contains("risk"));
        report.active = 0;
        report.failed = 1;
        assert!(guidance(&report, true).contains("eksik"));
        report.failed = 3;
        report.skipped = 0;
        report.unsupported = 0;
        let text = guidance(&report, true);
        assert!(text.contains("okunamadı"));
        assert_eq!(excerpt(text, 486., 14.), text);
    }

    #[test]
    fn compact_review_paging_is_read_only_and_resets_on_selection() {
        use winopt_ui::{
            Canvas, Input,
            controls::{Focus, Style},
        };
        let mut page = Profiles::default();
        let mut result = Advice {
            key: "oyun".into(),
            purpose: "oyun".into(),
            active: 1,
            ..Default::default()
        };
        for id in ["gaming.mode.on", "gaming.gamedvr.off"] {
            result.pending.push(crate::advice::Suggestion {
                id: id.into(),
                title: "Öneri".into(),
                description: "Açıklama".into(),
                caution: "Kayıt kullanılamayabilir.".into(),
                moderate: true,
                admin: true,
            });
        }
        let validated = validate(&serde_json::to_string(&result).unwrap(), "oyun").unwrap();
        result.pending[1].id = "gaming.mode.on".into();
        assert!(validate(&serde_json::to_string(&result).unwrap(), "oyun").is_err());
        page.report = Some(Ok(validated));
        assert!(page.ids().ends_with(&[15, 16, 17]));
        let mut canvas = Canvas::new(520., 395., false);
        let mut focus = Focus::default();
        for (key, expected) in [(0x27, 1), (0x27, 2), (0x27, 0), (0x25, 2)] {
            canvas.reset();
            let mut ui = Ui {
                canvas: &mut canvas,
                focus: &mut focus,
                now: 0.,
                input: Input {
                    key: Some(key),
                    ..Default::default()
                },
                style: Style {
                    surface: [0.; 4],
                    text: [1.; 4],
                    muted: [0.5; 4],
                    accent: [1.; 4],
                    edge: [0.; 4],
                },
            };
            assert!(page.draw(&mut ui, [0., 0., 520., 395.]).is_none());
            assert_eq!(page.detail, expected);
        }
        page.select(2);
        assert_eq!(page.detail, 0);
        assert_eq!(page.ids(), vec![10, 11, 12, 13, 14]);
    }

    #[test]
    fn long_turkish_labels_have_explicit_truncation() {
        assert_eq!(excerpt("İşlemci", 486., 15.), "İşlemci");
        assert!(excerpt(&"ŞĞİ".repeat(60), 486., 15.).ends_with('…'));
        assert_eq!(excerpt("a\nb", 486., 14.), "a b");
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
