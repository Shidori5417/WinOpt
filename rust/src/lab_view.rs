use crate::{baseline::Baseline, theme::*};
use eframe::egui::*;

struct Test {
    group: usize,
    command: &'static str,
    title: &'static str,
    hint: &'static str,
    seconds: u64,
}
const fn test(
    group: usize,
    command: &'static str,
    title: &'static str,
    hint: &'static str,
    seconds: u64,
) -> Test {
    Test {
        group,
        command,
        title,
        hint,
        seconds,
    }
}
const GROUPS: [&str; 4] = ["Karşılaştırma", "İşlemci ve oyun", "Windows", "Ağ"];
const TESTS: &[Test] = &[
    test(
        0,
        "baseline",
        "Yeni ölçüm",
        "Aynı yükte işlem öncesi ve sonrası çalıştırın. Beşer saniyelik üç örneğin ortalaması alınır. Son 20 ölçüm bu hesapta saklanır.",
        15,
    ),
    test(
        0,
        "history",
        "Ölçüm geçmişi",
        "Son ölçümü daha eski bir kayıtla karşılaştırın. CPU aralığı en yüksek ve en düşük örneğin farkıdır.",
        0,
    ),
    test(
        1,
        "game-load",
        "Oyun yükü",
        "Oyuna dönün ve aynı sahneyi 15 saniye açık tutun. Beş örnekle sistem genelindeki CPU ve GPU yükü ölçülür.",
        15,
    ),
    test(
        1,
        "game-check",
        "Ekran ve kayıt",
        "Grafik tercihlerini ve oyun araçlarını inceleyin. Uygulamaya özel GPU seçimi oyun kütüphanesinde yapılır.",
        0,
    ),
    test(
        1,
        "cpu30",
        "CPU ve RAM · 30 sn",
        "İş yükünü açık tutun. Aynı adlı işlemler birlikte gösterilir. Uygulamalar kapatılmaz.",
        30,
    ),
    test(
        1,
        "cpu60",
        "CPU ve RAM · 60 sn",
        "İş yükünü bir dakika sürdürün. Aynı adlı işlemler birlikte gösterilir. Uygulamalar kapatılmaz.",
        60,
    ),
    test(
        1,
        "thermal",
        "Isıl kısıtlama",
        "İş yükünü açık tutun. CPU ve Intel GPU için 10 örnek alınır. Donanım desteği gerekir.",
        0,
    ),
    test(
        2,
        "boot",
        "Açılış ve görevler",
        "Gecikmeler farklı açılışlara ait olabilir. Windows olayları ve görünür zamanlanmış görevler incelenir.",
        0,
    ),
    test(
        2,
        "disk",
        "SSD ve TRIM",
        "Disk sağlık sayaçları ve TRIM ilkesi okunur. İlke tek başına fiziksel işlemin bittiğini göstermez.",
        0,
    ),
    test(
        2,
        "power",
        "Uyku ve uyandırma",
        "Güç planları, uyku engelleri ve son uyandırma kaynağı sorgulanır. Bazı raporlar yönetici izni ister.",
        0,
    ),
    test(
        3,
        "quality",
        "Yerel ağ ve internet",
        "Ağ geçidine ve 1.1.1.1 adresine paralel olarak 20 ping gönderilir. Geçit doğrulanamazsa yalnızca internet ölçülür.",
        0,
    ),
    test(
        3,
        "ipv4",
        "IPv4",
        "1.1.1.1 adresine 12 ping gönderilir. UDP çıkış yolu ile ICMP yolu farklı olabilir.",
        0,
    ),
    test(
        3,
        "ipv6",
        "IPv6",
        "2606:4700:4700::1111 adresine 12 ping gönderilir. UDP çıkış yolu ile ICMP yolu farklı olabilir.",
        0,
    ),
    test(
        3,
        "idle",
        "Boşta",
        "Aktarımları duraklatın. 1.1.1.1 adresine 20 ping gönderilir. Bu ölçüm önceki boşta referansının yerini alır.",
        0,
    ),
    test(
        3,
        "download",
        "İndirme",
        "Boşta ölçümünden sonraki 10 dakika içinde hızlı bir indirme başlatıp testi çalıştırın. WinOpt dosya indirmez, 1.1.1.1 adresine 20 ping gönderir.",
        0,
    ),
    test(
        3,
        "upload",
        "Yükleme",
        "Boşta ölçümünden sonraki 10 dakika içinde hızlı bir yükleme başlatıp testi çalıştırın. WinOpt dosya yüklemez, 1.1.1.1 adresine 20 ping gönderir.",
        0,
    ),
];
impl Test {
    fn args(&self) -> Vec<String> {
        let mut args = vec!["lab".into(), self.command.into()];
        if self.group == 0 {
            args.push("--json".into());
        }
        args
    }
}
#[derive(Default)]
pub struct Lab {
    selected: usize,
    rows: Vec<Baseline>,
    reference: usize,
    output: Option<Result<String, String>>,
}
fn date(t: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(t)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y  %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| t.replace('T', " "))
}
impl Lab {
    pub fn select_quality(&mut self) {
        if let Some(i) = TESTS.iter().position(|t| t.command == "quality") {
            self.selected = i;
            self.clear();
        }
    }
    fn clear(&mut self) {
        self.output = None;
        self.rows.clear();
        self.reference = 1;
    }
    pub fn receive(&mut self, r: Result<String, String>) {
        self.clear();
        self.output = Some(r.and_then(|raw| {
            if TESTS[self.selected].group != 0 {
                return Ok(raw);
            }
            let rows: Vec<Baseline> =
                serde_json::from_str(&raw).map_err(|_| "Ölçüm verisi okunamadı.")?;
            if rows.is_empty() {
                return Ok(
                    "Henüz ölçüm yok. Yeni ölçüm sekmesinde ilk referansınızı oluşturun.".into(),
                );
            }
            self.rows = rows;
            Ok(String::new())
        }));
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        busy: bool,
        elapsed: Option<u64>,
    ) -> Option<Vec<String>> {
        let mut start = None;
        ui.label(bold("Test merkezi", 28.));
        ui.add_enabled_ui(!busy, |ui| {
            let previous = self.selected;
            ui.horizontal_wrapped(|ui| {
                for (g, title) in GROUPS.iter().enumerate() {
                    if ui
                        .selectable_label(TESTS[self.selected].group == g, bold(*title, 16.))
                        .clicked()
                        && TESTS[self.selected].group != g
                    {
                        self.selected = TESTS.iter().position(|t| t.group == g).unwrap_or(0);
                    }
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let g = TESTS[self.selected].group;
                for (i, t) in TESTS.iter().enumerate().filter(|(_, t)| t.group == g) {
                    ui.selectable_value(&mut self.selected, i, t.title);
                }
            });
            if self.selected != previous {
                self.clear();
            }
        });
        let t = &TESTS[self.selected];
        p.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(t.hint);
            ui.add_space(3.);
            if let Some(seconds) = elapsed {
                if t.seconds > 0 {
                    ui.add(
                        ProgressBar::new((seconds as f32 / t.seconds as f32).min(1.)).text(
                            if seconds < t.seconds {
                                format!("Ölçülüyor  ·  {seconds} / {} sn", t.seconds)
                            } else {
                                "Sonuç hazırlanıyor…".into()
                            },
                        ),
                    );
                } else {
                    ui.colored_label(p.accent, "İnceleniyor…");
                }
            } else {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        if p.button(
                            ui,
                            if t.command == "history" {
                                "Geçmişi getir"
                            } else {
                                "Başlat"
                            },
                            true,
                        )
                        .clicked()
                        {
                            self.clear();
                            start = Some(t.args());
                        }
                        if t.seconds > 0 {
                            ui.colored_label(p.muted, format!("Yaklaşık {} saniye", t.seconds));
                        }
                    });
                });
            }
        });
        if !self.rows.is_empty() {
            self.history(ui, p);
        } else if let Some(r) = &self.output {
            match r {
                Err(e) => {
                    ui.colored_label(p.warn, e);
                }
                Ok(text) => {
                    ui.horizontal(|ui| {
                        ui.label(bold("Sonuç", 18.));
                        if ui.small_button("Kopyala").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                    ScrollArea::vertical()
                        .id_salt(("lab", self.selected))
                        .max_height((ui.clip_rect().bottom() - ui.cursor().top() - 26.).max(215.))
                        .show(ui, |ui| {
                            ui.add(Label::new(text.trim()).wrap().selectable(true));
                        });
                }
            }
        }
        start
    }
    fn history(&mut self, ui: &mut Ui, p: Palette) {
        let newest = &self.rows[0];
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Son ölçüm", 18.));
            ui.colored_label(p.muted, date(&newest.time));
        });
        ui.columns(3, |cols| {
            for (col, (title, number, color)) in cols.iter_mut().zip([
                ("İşlemci", format!("%{:.1}", newest.cpu), p.accent),
                ("Bellek", format!("{:.2} GiB", newest.ram), p.purple),
                ("Boş alan", format!("{:.1} GiB", newest.free), p.green),
            ]) {
                p.card().show(col, |ui| {
                    ui.set_width(ui.available_width());
                    ui.colored_label(p.muted, title);
                    ui.label(bold(number, 21.).color(color));
                });
            }
        });
        if let Some(old) = self.rows.get(self.reference) {
            ui.label(bold(format!("{} ile karşılaştırma", date(&old.time)), 16.));
            ui.label(newest.compare(old).trim_start_matches("Son iki ölçüm • "));
        } else {
            ui.colored_label(
                p.muted,
                "Karşılaştırma için aynı yükle ikinci bir ölçüm alın.",
            );
        }
        ui.separator();
        ui.label(bold("Referans seçin", 16.));
        ScrollArea::vertical()
            .id_salt("lab-history")
            .max_height(320.)
            .show(ui, |ui| {
                for (i, row) in self.rows.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        if i == 0 {
                            ui.colored_label(p.accent, "Son");
                        } else {
                            ui.radio_value(&mut self.reference, i, "");
                        }
                        ui.label(date(&row.time));
                        ui.add(
                            ProgressBar::new((row.cpu / 100.) as f32)
                                .fill(p.accent)
                                .desired_width(88.)
                                .text(format!("%{:.1}", row.cpu)),
                        );
                        ui.label(format!(
                            "Aralık {:.1} puan   ·   {:.2}/{:.2} GiB RAM   ·   {:.1} GiB boş",
                            row.range, row.ram, row.total, row.free
                        ));
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_commands_are_unique_and_history_is_structured() {
        let ids: std::collections::BTreeSet<_> = TESTS.iter().map(|t| t.command).collect();
        assert_eq!(ids.len(), 16);
        assert!(ids.contains("quality"));
        for t in TESTS {
            assert_eq!(
                t.args().contains(&"--json".into()),
                matches!(t.command, "baseline" | "history")
            );
        }
    }
    #[test]
    fn invalid_data_and_cancellation_clear_old_results() {
        let mut lab = Lab::default();
        lab.receive(Ok(
            r#"[{"Time":"2026-01-02T12:10:20","Cpu":20,"Range":4,"Ram":6,"Total":16,"Free":50}]"#
                .into(),
        ));
        assert_eq!(lab.rows.len(), 1);
        lab.receive(Err("Durduruldu".into()));
        assert!(lab.rows.is_empty());
        lab.receive(Ok("{}".into()));
        assert!(lab.output.unwrap().is_err());
    }
}
