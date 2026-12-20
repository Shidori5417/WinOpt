use crate::{advice::Advice, theme::*};
use egui::*;
use std::collections::BTreeSet;
const PURPOSES: [(&str, &str); 4] = [
    ("auto", "Otomatik"),
    ("oyun", "Oyun"),
    ("gelistirici", "Geliştirme"),
    ("gizlilik", "Gizlilik"),
];
#[derive(Default)]
pub struct Scan {
    purpose: usize,
    report: Option<Advice>,
    selected: BTreeSet<String>,
    message: Option<Result<String, String>>,
}
pub enum Action {
    Read(Vec<String>),
    Review(Vec<String>),
    Page(usize),
    Inspect(String),
}
impl Scan {
    #[cfg(feature = "image")]
    pub fn ready(&self) -> bool {
        self.report.is_some()
    }
    fn reset(&mut self) {
        self.selected.clear();
        self.report = None;
        self.message = None;
    }
    fn analyze(&mut self) -> Action {
        self.reset();
        let purpose = PURPOSES.get(self.purpose).map_or("auto", |p| p.0);
        Action::Read(vec!["analysis".into(), purpose.into(), "--json".into()])
    }
    pub fn receive(&mut self, args: &[String], write: bool, result: Result<String, String>) {
        if write {
            self.reset();
        }
        if args.first().is_some_and(|s| s == "analysis") {
            let expected = PURPOSES.get(self.purpose).map(|p| p.0);
            // A late reply for another purpose must not clear the newer selection,
            // even if the old worker returned a parse error or cancellation.
            if expected.is_some() && args.get(1).map(String::as_str) != expected {
                return;
            }
            self.reset();
            let value = result.and_then(|s| {
                serde_json::from_str::<Advice>(&s)
                    .map_err(|e| format!("Analiz sonucu okunamadı • {e}"))
            });
            match value {
                Ok(report)
                    if Some(report.purpose.as_str()) == expected
                        && crate::presets::PRESETS.iter().any(|p| {
                            let mut seen = BTreeSet::new();
                            p.key == report.key
                                && report.pending.len() <= p.ids.len()
                                && report
                                    .pending
                                    .iter()
                                    .all(|r| seen.insert(&r.id) && p.ids.contains(&r.id.as_str()))
                        }) =>
                {
                    self.report = Some(report)
                }
                Ok(_) => {
                    self.message = Some(Err(
                        "Analiz seçilen amaç veya katalog ile eşleşmiyor. Tekrar tarayın.".into(),
                    ))
                }
                Err(e) => self.message = Some(Err(e)),
            }
        } else if write || result.is_err() || args.first().is_some_and(|s| s == "measure") {
            self.message = Some(result);
        }
    }
    fn review(&self) -> Option<Action> {
        let ids = self
            .report
            .as_ref()?
            .pending
            .iter()
            .filter(|r| self.selected.contains(&r.id))
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return None;
        }
        Some(Action::Review(vec![
            "profiles".into(),
            "apply".into(),
            "--only".into(),
            ids.join(","),
            "--yes".into(),
        ]))
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool, manual: bool) -> Option<Action> {
        let action = ui
            .add_enabled_ui(!busy, |ui| self.controls(ui, p, manual))
            .inner;
        if let Some(result) = &self.message {
            match result {
                Ok(s) => ui.label(s.trim()),
                Err(e) => ui.colored_label(p.warn, e.trim()),
            };
        }
        action
    }
    fn controls(&mut self, ui: &mut Ui, p: Palette, manual: bool) -> Option<Action> {
        let mut action = p.card().show(ui, |ui| self.header(ui, p, manual)).inner;
        if !manual {
            if let Some(report) = &self.report
                && !report.pending.is_empty()
            {
                for row in &report.pending {
                    p.card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut chosen = self.selected.contains(&row.id);
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut chosen, bold(&row.title, 16.)).changed() {
                                if chosen {
                                    self.selected.insert(row.id.clone());
                                } else {
                                    self.selected.remove(&row.id);
                                }
                            }
                            if row.moderate {
                                ui.colored_label(p.warn, "Orta risk");
                            } else {
                                ui.colored_label(p.green, "Düşük risk");
                            }
                            if row.admin {
                                ui.colored_label(p.warn, "Yönetici");
                            }
                        });
                        ui.colored_label(p.muted, &row.description);
                        if !row.caution.is_empty() {
                            ui.colored_label(p.warn, &row.caution);
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !self.selected.is_empty(),
                            Button::new(format!("Seçimi önizle ({})", self.selected.len())),
                        )
                        .clicked()
                    {
                        action = self.review();
                    }
                    if ui.button("Seçimi temizle").clicked() {
                        self.selected.clear();
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                for (name, id) in [
                    ("Donanım", 33),
                    ("Başlangıç", 13),
                    ("Disk temizliği", 16),
                    ("Test merkezi", 27),
                    ("Profiller", 22),
                ] {
                    if ui.link(name).clicked() {
                        action = Some(Action::Page(id));
                    }
                }
                if ui.link("5 sn ölç").clicked() {
                    action = Some(Action::Read(vec!["measure".into()]));
                }
            });
        }
        action
    }
    fn header(&mut self, ui: &mut Ui, p: Palette, manual: bool) -> Option<Action> {
        let mut action = None;
        ui.set_width(ui.available_width());
        ui.label(bold(
            if manual {
                "Kullanım amacına göre profil önerisi"
            } else {
                "Akıllı optimizasyon"
            },
            19.,
        ));
        ui.horizontal_wrapped(|ui| {
            for (i, (_, title)) in PURPOSES.iter().enumerate() {
                if ui.selectable_value(&mut self.purpose, i, *title).changed() {
                    self.reset();
                }
            }
            if p.button(ui, "Analiz et", true).clicked() {
                action = Some(self.analyze());
            }
        });
        if let Some(report) = &self.report {
            ui.horizontal_wrapped(|ui| {
                ui.label(bold(&report.title, 17.).color(p.accent));
                ui.label(&report.description);
                if ui
                    .button(if manual {
                        "Önerilen profili seç"
                    } else {
                        "Tam profili incele"
                    })
                    .clicked()
                {
                    action = Some(Action::Inspect(report.key.clone()));
                }
            });
            if !report.reason.is_empty() {
                ui.colored_label(
                    p.muted,
                    format!("{}  ·  {}", report.sampled_at, report.reason),
                );
            }
            if manual {
                ui.colored_label(p.muted,"Analiz seçiminizi değiştirmez. Önerilen profili seçerseniz aşağıdaki liste yenilenir.");
                ui.label(format!(
                    "{} öneri  ·  {} etkin  ·  {} uyumsuz  ·  {} okunamadı",
                    report.pending.len(),
                    report.active,
                    report.unsupported,
                    report.failed
                ));
            }
            if report.skipped > 0 {
                if report.skipped_risk.checked_add(report.skipped_admin) == Some(report.skipped) {
                    ui.colored_label(
                        p.warn,
                        format!(
                            "Öneri dışında kalanlar  ·  {} risk düzeyi  ·  {} yönetici izni",
                            report.skipped_risk, report.skipped_admin
                        ),
                    );
                } else {
                    ui.colored_label(
                        p.warn,
                        format!("{} ayar yetki veya risk nedeniyle atlandı.", report.skipped),
                    );
                }
            }
            if !manual {
                for line in &report.summary {
                    ui.colored_label(p.muted, line);
                }
                ui.separator();
                let counts = format!(
                    "{} öneri  ·  {} etkin  ·  {} uyumsuz  ·  {} okunamadı",
                    report.pending.len(),
                    report.active,
                    report.unsupported,
                    report.failed
                );
                ui.label(counts);
                if report.pending.is_empty() {
                    ui.colored_label(p.muted, "Bu profil için uygulanabilir yeni öneri yok.");
                }
            }
        } else {
            ui.colored_label(p.muted,if manual{"Öneriyi inceleyip isterseniz seçiminize aktarın."}else{"Donanımı, başlangıç kayıtlarını ve güncel ayarları inceleyin. Analiz sistemde değişiklik yapmaz."});
        }
        action
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> String {
        let preset = &crate::presets::PRESETS[1];
        let report = Advice {
            purpose: "oyun".into(),
            key: preset.key.into(),
            pending: preset
                .ids
                .iter()
                .map(|id| crate::advice::Suggestion {
                    id: id.to_string(),
                    title: "Test".into(),
                    description: String::new(),
                    caution: String::new(),
                    moderate: false,
                    admin: false,
                })
                .collect(),
            ..Default::default()
        };
        serde_json::to_string(&report).unwrap()
    }
    #[test]
    fn late_analysis_cannot_replace_the_current_selection() {
        let mut scan = Scan::default();
        let Action::Read(old) = scan.analyze() else {
            panic!()
        };
        scan.purpose = 1;
        let Action::Read(current) = scan.analyze() else {
            panic!()
        };
        scan.receive(&current, false, Ok(fixture()));
        scan.selected
            .insert(crate::presets::PRESETS[1].ids[0].into());
        for result in [Err("Tarama durduruldu.".into()), Ok("invalid".into())] {
            scan.receive(&old, false, result);
            assert!(scan.review().is_some() && scan.message.is_none());
        }
        let mut report: serde_json::Value = serde_json::from_str(&fixture()).unwrap();
        let rows = report["pending"].as_array_mut().unwrap();
        rows.push(rows[0].clone());
        scan.receive(&current, false, Ok(report.to_string()));
        assert!(scan.report.is_none() && scan.message.is_some_and(|m| m.is_err()));
    }
    #[test]
    fn scans_never_preselect_or_reuse_a_stale_selection() {
        let mut scan = Scan {
            purpose: 1,
            ..Default::default()
        };
        let Action::Read(args) = scan.analyze() else {
            panic!()
        };
        scan.receive(&args, false, Ok(fixture()));
        assert!(scan.report.is_some() && scan.review().is_none());
        let id = crate::presets::PRESETS[1].ids[0];
        scan.selected.insert(id.to_string());
        scan.selected.insert("not-a-recommendation".into());
        let Action::Review(apply) = scan.review().unwrap() else {
            panic!()
        };
        assert_eq!(
            crate::desktop::preview(&apply).unwrap(),
            ["profiles", "review", "--only", id, "--snapshot", "new"]
        );
        scan.receive(&apply, true, Err("Durum değişti".into()));
        assert!(scan.review().is_none() && scan.selected.is_empty());
        scan.purpose = 2;
        scan.receive(&args, false, Ok(fixture()));
        assert!(scan.report.is_none());
    }
    #[test]
    fn out_of_range_purpose_and_all_modes_draw_without_panicking() {
        let ctx = Context::default();
        crate::theme::fonts(&ctx);
        let palette = Palette::get(false);
        for (idx, &(purpose_key, _)) in PURPOSES.iter().enumerate() {
            let mut scan = Scan {
                purpose: idx,
                ..Default::default()
            };
            let preset = crate::presets::PRESETS
                .iter()
                .find(|p| {
                    p.key
                        == if purpose_key == "auto" {
                            "dengeli"
                        } else {
                            purpose_key
                        }
                })
                .unwrap();
            let report = Advice {
                purpose: purpose_key.into(),
                key: preset.key.into(),
                title: preset.title.into(),
                description: preset.description.into(),
                summary: vec!["RAM 8.0 / 16.0 GiB".into()],
                pending: vec![crate::advice::Suggestion {
                    id: preset.ids[0].into(),
                    title: "Test".into(),
                    description: "Açıklama".into(),
                    caution: String::new(),
                    moderate: false,
                    admin: false,
                }],
                ..Default::default()
            };
            scan.receive(
                &["analysis".into(), purpose_key.into(), "--json".into()],
                false,
                Ok(serde_json::to_string(&report).unwrap()),
            );
            assert!(scan.report.is_some());
            for manual in [true, false] {
                let _ = ctx.run(RawInput::default(), |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let _ = scan.draw(ui, palette, false, manual);
                    });
                });
            }
        }
        let mut invalid = Scan {
            purpose: 99,
            ..Default::default()
        };
        let Action::Read(args) = invalid.analyze() else {
            panic!()
        };
        assert_eq!(args, ["analysis", "auto", "--json"]);
        invalid.receive(&args, false, Ok(fixture()));
        assert!(invalid.report.is_none() && invalid.message.as_ref().is_some_and(Result::is_err));
    }
}
