use crate::{
    dns_report::{DnsRun, Report},
    theme::*,
};
use egui::*;
pub enum Action {
    Run(Vec<String>),
    Clear,
    Export,
    Select(String),
    Open(usize),
}
pub struct Dns {
    pub refresh: bool,
    rounds: usize,
    ping: bool,
    save: bool,
    history: Vec<DnsRun>,
    selected: Option<usize>,
    live: Option<Report>,
    status: Option<Result<String, String>>,
    warning: Option<String>,
}
impl Default for Dns {
    fn default() -> Self {
        Self {
            refresh: true,
            rounds: 3,
            ping: true,
            save: true,
            history: vec![],
            selected: None,
            live: None,
            status: None,
            warning: None,
        }
    }
}
fn stamp(r: &DnsRun) -> String {
    let date = chrono::DateTime::parse_from_rfc3339(&r.time)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y  %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default();
    format!("{date}  ·  {} tur", r.rounds)
}
fn ms(n: Option<f64>) -> String {
    n.map_or_else(|| "—".into(), |n| format!("{n:.1}").replace('.', ","))
}
fn parse_live(raw: &str) -> Result<Report, String> {
    let r: Report = serde_json::from_str(raw).map_err(|_| "DNS sonucu okunamadı.")?;
    if !r.run.valid()
        || r.run.timings.len() != r.details.len()
        || r.pings.iter().any(|p| p.sent == 0 || p.sent < p.received)
    {
        return Err("DNS ölçümü eksik.".into());
    }
    Ok(r)
}
impl Dns {
    pub fn receive(&mut self, args: &[String], result: Result<String, String>) {
        match args.get(1).map(String::as_str) {
            Some("--history") => {
                let data = result.and_then(|s| {
                    serde_json::from_str::<Vec<DnsRun>>(&s).map_err(|e| e.to_string())
                });
                let old = self
                    .selected
                    .and_then(|i| self.history.get(i))
                    .map(|r| r.time.clone());
                self.history.clear();
                self.selected = None;
                match data {
                    Ok(rows) => {
                        self.warning = None;
                        self.history = rows.into_iter().filter(DnsRun::valid).take(20).collect();
                        self.selected = self
                            .history
                            .iter()
                            .position(|r| Some(&r.time) == old.as_ref())
                            .or_else(|| {
                                (self.live.is_none() && !self.history.is_empty()).then_some(0)
                            });
                    }
                    Err(e) => self.warning = Some(format!("Geçmiş okunamadı • {e}")),
                }
            }
            Some("--clear-history") => {
                if result.is_ok() {
                    self.history.clear();
                    self.selected = None;
                    self.warning = None;
                }
                self.status = Some(result);
            }
            Some("--quality" | "--export") => self.status = Some(result),
            _ => {
                self.selected = None;
                self.live = None;
                match result.and_then(|s| parse_live(&s)) {
                    Ok(report) => {
                        if let Some(e) = &report.save_error {
                            self.status =
                                Some(Err(format!("Ölçüm tamamlandı ancak kaydedilemedi • {e}")));
                        } else if args.iter().any(|a| a == "--save") {
                            self.history.insert(0, report.run.clone());
                            self.history.truncate(20);
                            self.warning = None;
                            self.status = None;
                        } else {
                            self.status = None;
                        }
                        self.live = Some(report);
                    }
                    Err(e) => self.status = Some(Err(e)),
                }
            }
        }
    }
    fn args(&self) -> Vec<String> {
        let mut a = vec![
            "bench".into(),
            "--rounds".into(),
            self.rounds.to_string(),
            "--json".into(),
        ];
        if self.save {
            a.push("--save".into());
        }
        if !self.ping {
            a.push("--no-ping".into());
        }
        a
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        busy: bool,
        progress: Option<u8>,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("DNS testi", 28.));
            for (id, title) in [(7, "Ağ ayarları"), (9, "Trafik")] {
                if ui.link(title).clicked() {
                    action = Some(Action::Open(id));
                }
            }
        });
        ui.add_enabled_ui(!busy,|ui|{
 p.card().show(ui,|ui|{
 ui.set_width(ui.available_width());
 ui.horizontal_wrapped(|ui|{
 ui.label("Tur");
 ui.add(DragValue::new(&mut self.rounds).range(1..=10));
 ui.checkbox(&mut self.ping,"Ping ve jitter");
 ui.checkbox(&mut self.save,"Geçmişe kaydet");
 if p.button(ui,"Testi başlat",true).clicked(){
 self.live=None;self.selected=None;self.status=None;
 action=Some(Action::Run(self.args()));
 }
 if ui.button("Bağlantı kalitesi").clicked(){self.status=None;action=Some(Action::Run(vec!["bench".into(),"--quality".into()]));}
 });
 ui.colored_label(p.muted,"Test internet kullanır. DNS ayarları değişmez. Üç denemede hiç yanıt vermeyen sunucu atlanır.");
 });
 ui.horizontal_wrapped(|ui|{
 if self.live.is_some(){ui.selectable_value(&mut self.selected,None,"Son test");}
 ComboBox::from_id_salt("dns_runs").width(226.).selected_text(self.selected.and_then(|i|self.history.get(i)).map(stamp).unwrap_or_else(||format!("Geçmiş  ·  {} kayıt",self.history.len()))).show_ui(ui,|ui|{
 for (i,r) in self.history.iter().enumerate(){ui.selectable_value(&mut self.selected,Some(i),stamp(r));}
 });
 if ui.button("Yenile").clicked(){self.refresh=true;}
 if ui.add_enabled(!self.history.is_empty(),Button::new("JSON aktar")).clicked(){action=Some(Action::Export);}
 if ui.add_enabled(!self.history.is_empty()||self.warning.is_some(),Button::new("Geçmişi sil")).clicked(){action=Some(Action::Clear);}
 });
 });
        if let Some(v) = progress {
            ui.add(ProgressBar::new(v as f32 / 100.).show_percentage());
        }
        if let Some(w) = &self.warning {
            ui.colored_label(p.warn, w);
        }
        if let Some(status) = &self.status {
            match status {
                Ok(t) => ui.label(t.trim()),
                Err(e) => ui.colored_label(p.warn, e.trim()),
            };
        }
        if let Some(i) = self.selected {
            if let Some(r) = self.history.get(i) {
                table(ui, p, r, None, self.history.get(i + 1));
            }
        } else if let Some(live) = &self.live {
            let r = &live.run;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    if live.suggestion.is_some() {
                        p.green
                    } else {
                        p.fg
                    },
                    &live.message,
                );
                if !r.vpn
                    && !r.intercepted
                    && let Some(id) = &live.suggestion
                    && r.timings
                        .iter()
                        .any(|t| t.provider.as_ref() == Some(id) && t.median.is_some())
                    && ui
                        .add_enabled(!busy, Button::new("Ağ ayarlarında seç"))
                        .clicked()
                {
                    action = Some(Action::Select(id.clone()));
                }
            });
            table(ui, p, r, Some(live), None);
            if !live.pings.is_empty() {
                ui.label(bold("Ping sonuçları", 18.));
                for t in &live.pings {
                    let detail = if t.received == 0 {
                        format!("{} pakete yanıt yok. Ping engellenmiş olabilir.", t.sent)
                    } else {
                        format!(
                            "Ort. {} ms   ·   Min. {}   ·   Maks. {}   ·   Jitter {} ms   ·   Kayıp %{:.0}",
                            ms(t.mean),
                            ms(t.min),
                            ms(t.max),
                            ms(t.jitter),
                            100. * (t.sent - t.received) as f64 / t.sent as f64
                        )
                    };
                    ui.label(format!("{}   ·   {detail}", t.target));
                }
            }
        } else if !busy && self.history.is_empty() && self.status.is_none() {
            ui.label("Henüz ölçüm yok. Sağlayıcıların yanıt sürelerini karşılaştırmak için testi başlatın.");
        }
        action
    }
}
fn fastest(run: &DnsRun) -> Option<usize> {
    if run.vpn || run.intercepted {
        return None;
    }
    run.timings
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let median = t.median?;
            (t.attempts >= 3 && t.failures as f64 / (t.attempts as f64) < 0.1)
                .then_some((i, median))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(i, _)| i)
}
fn table(ui: &mut Ui, p: Palette, run: &DnsRun, live: Option<&Report>, old: Option<&DnsRun>) {
    let best = fastest(run);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label(bold(
            if live.is_some() {
                "Canlı sonuç"
            } else {
                "Kayıtlı ölçüm"
            },
            18.,
        ));
        ui.colored_label(
            p.muted,
            format!("{}  ·  {} alan adı  ·  ms", stamp(run), run.domains),
        );
    });
    if let Some(kind) = &run.gateway_kind {
        ui.colored_label(p.muted, format!("Ağ geçidi bağlantısı • {kind}"));
    }
    if run.vpn {
        let names = live
            .map(|report| report.vpn_adapters.join(", "))
            .unwrap_or_default();
        let label = if names.is_empty() {
            "VPN algılandı".into()
        } else {
            format!("VPN algılandı ({names})")
        };
        ui.colored_label(p.warn, format!("{label}. Tünel sonuçları etkileyebilir."));
    }
    if run.intercepted {
        ui.colored_label(
            p.warn,
            "DNS sorgularına aracı yanıt verdi. Sağlayıcılar karşılaştırılamaz.",
        );
    } else if live.is_some() {
        ui.colored_label(
            p.muted,
            "Kontrol adresinden geçerli bir DNS yanıtı alınmadı.",
        );
    }
    if let Some(prev) = old {
        if run.timings.iter().any(|t| run.delta(t, prev).is_some()) {
            ui.colored_label(
                p.muted,
                format!(
                    "Fark, {} ölçümüne göredir. Eksi değer daha hızlıdır.",
                    stamp(prev)
                ),
            );
        } else {
            ui.colored_label(p.muted, "Önceki ölçümle karşılaştırılabilir sonuç yok.");
        }
    }
    let max = run
        .timings
        .iter()
        .filter_map(|t| t.median)
        .fold(1.0, f64::max);
    let bar = (ui.available_width() - 531.).clamp(62., 280.);
    ScrollArea::horizontal()
        .id_salt("dns-grid-scroll")
        .show(ui, |ui| {
            Grid::new(("dns-results", live.is_some()))
                .striped(true)
                .min_col_width(39.)
                .spacing([14., 10.])
                .show(ui, |ui| {
                    for label in [
                        "Sağlayıcı",
                        "Medyan",
                        "Süre",
                        if live.is_some() { "İlk tur" } else { "Fark" },
                        "P90 / P95",
                        "Hata · Yanıt",
                    ] {
                        ui.colored_label(p.muted, label);
                    }
                    ui.end_row();
                    for (i, t) in run.timings.iter().enumerate() {
                        let extra = live.and_then(|l| l.details.get(i));
                        ui.vertical(|ui| {
                            ui.set_width(148.);
                            let name = if best == Some(i) {
                                format!("{} • En hızlı", t.label)
                            } else {
                                t.label.clone()
                            };
                            ui.add(
                                Label::new(bold(&name, 14.).color(if best == Some(i) {
                                    p.green
                                } else {
                                    p.fg
                                }))
                                .truncate(),
                            )
                            .on_hover_text(&t.label);
                            if let Some(d) = extra {
                                ui.colored_label(p.muted, &d.ip);
                            }
                        });
                        let color =
                            if t.median.is_none() || t.failures as f64 / t.attempts as f64 >= 0.1 {
                                p.warn
                            } else if best == Some(i) {
                                p.green
                            } else {
                                p.accent
                            };
                        ui.colored_label(
                            color,
                            t.median
                                .map_or_else(|| "Yanıt yok".to_string(), |m| ms(Some(m))),
                        );
                        let (rect, resp) = ui.allocate_exact_size(vec2(bar, 8.), Sense::hover());
                        ui.painter().rect_filled(rect, 4., p.border);
                        if let Some(n) = t.median {
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    rect.min,
                                    vec2((bar * (n / max) as f32).max(2.), 8.),
                                ),
                                4.,
                                color,
                            );
                        }
                        if let Some(d) = extra {
                            resp.on_hover_text(format!("En yavaş yanıt {} ms", ms(d.worst)));
                            ui.label(ms(d.cold));
                        } else if let Some(delta) = old.and_then(|o| run.delta(t, o)) {
                            ui.colored_label(
                                if delta < 0. { p.green } else { p.fg },
                                format!("{delta:+.1}").replace('.', ","),
                            );
                        } else {
                            ui.label("—");
                        }
                        ui.label(format!("{} / {}", ms(t.p90), ms(t.p95)));
                        if live.is_some() && t.median.is_none() && t.failures == t.attempts {
                            ui.colored_label(p.warn, format!("{} • Atlandı", t.attempts))
                                .on_hover_text(format!(
                                    "{} denemede yanıt alınamadığı için testten çıkarıldı.",
                                    t.attempts
                                ));
                        } else {
                            ui.label(format!(
                                "{}/{} · %{:.1}",
                                t.failures,
                                t.attempts,
                                100. * (t.attempts - t.failures) as f64 / t.attempts as f64
                            ));
                        }
                        ui.end_row();
                    }
                });
        });
}

#[cfg(any(test, feature = "image"))]
impl Dns {
    pub fn example(&mut self, history: bool) {
        self.refresh = false;
        let mut times = vec![];
        let mut details = vec![];
        for (id, label, ip, n) in [
            (Some("dns.cloudflare"), "Cloudflare", "1.1.1.1", Some(11.7)),
            (Some("dns.google"), "Google", "8.8.8.8", Some(19.4)),
            (None, "Mevcut DNS 1", "192.0.2.8", Some(26.8)),
            (Some("dns.quad9"), "Quad9", "9.9.9.9", None),
        ] {
            times.push(serde_json::json!({"Provider":id,"Label":label,"Median":n,"P90":n.map(|v|v+3.8),"Failures":if n.is_some(){0}else{3},"Attempts":if n.is_some(){30}else{3}}));
            details
                .push(serde_json::json!({"ip":ip,"cold":n.map(|v|v+2.4),"worst":n.map(|v|v+6.1)}));
        }
        let run = serde_json::json!({"Time":"2026-12-14T15:08:12+03:00","Rounds":3,"Domains":10,"Vpn":false,"Intercepted":false,"Timings":times});
        let mut old = run.clone();
        old["Time"] = "2026-12-12T11:01:27+03:00".into();
        old["Timings"][0]["Median"] = 14.4.into();
        old["Timings"][1]["Median"] = 17.6.into();
        self.receive(
            &["bench".into(), "--history".into()],
            Ok(serde_json::json!([old]).to_string()),
        );
        let data = serde_json::json!({"run":run,"details":details,"pings":[{"target":"1.1.1.1","sent":20,"received":20,"mean":12.5,"min":10.0,"max":17.0,"jitter":1.5}],"message":"Örnek ölçüm • Cloudflare en hızlı güvenilir sağlayıcı.","suggestion":"dns.cloudflare","save_error":null});
        self.receive(&self.args(), Ok(data.to_string()));
        if history {
            self.selected = Some(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fastest_requires_reliable_comparable_results() {
        let mut dns = Dns::default();
        dns.example(false);
        let run = &mut dns.live.as_mut().unwrap().run;
        assert_eq!(fastest(run), Some(0));
        run.timings[0].failures = 3;
        assert_eq!(fastest(run), Some(1));
        run.timings[1].failures = 10;
        assert_eq!(fastest(run), Some(2));
        run.intercepted = true;
        assert_eq!(fastest(run), None);
        run.intercepted = false;
        run.vpn = true;
        assert_eq!(fastest(run), None);
    }
    #[test]
    fn live_details_never_enter_history() {
        let mut dns = Dns::default();
        dns.example(true);
        assert_eq!(dns.history.len(), 2);
        let raw = serde_json::to_string(&dns.history).unwrap();
        assert!(!raw.contains("192.0.2.8"));
        assert!(!raw.contains("1.1.1.1"));
        let live = dns.live.as_ref().unwrap();
        assert_eq!(live.details[2].ip, "192.0.2.8");
        let mut data = serde_json::to_value(live).unwrap();
        data["vpn_adapters"] = serde_json::json!(["Özel Tünel"]);
        data["run"]["Vpn"] = true.into();
        assert!(
            !serde_json::to_string(&parse_live(&data.to_string()).unwrap().run)
                .unwrap()
                .contains("Özel Tünel")
        );
        let r = &dns.history[0];
        let old = &dns.history[1];
        assert!(r.delta(&r.timings[0], old).unwrap() < -2.);
        assert_eq!(r.delta(&r.timings[2], old), None);
    }
    #[test]
    fn failed_clear_preserves_rows_and_failed_scan_discards_suggestion() {
        let mut dns = Dns::default();
        dns.example(false);
        let clear = vec!["bench".into(), "--clear-history".into(), "--yes".into()];
        dns.receive(&clear, Err("locked".into()));
        assert_eq!(dns.history.len(), 2);
        dns.receive(&dns.args(), Err("cancelled".into()));
        assert!(dns.live.is_none());
        dns.receive(&clear, Ok("ok".into()));
        assert!(dns.history.is_empty());
    }
    #[test]
    fn flags_and_failed_save() {
        let mut dns = Dns {
            save: false,
            ping: false,
            ..Default::default()
        };
        assert_eq!(
            dns.args(),
            ["bench", "--rounds", "3", "--json", "--no-ping"]
        );
        dns.save = true;
        dns.example(false);
        let mut raw = serde_json::to_value(dns.live.as_ref().unwrap()).unwrap();
        raw["save_error"] = "locked".into();
        dns.receive(&dns.args(), Ok(raw.to_string()));
        assert!(dns.live.is_some());
        assert_eq!(dns.history.len(), 2);
        assert!(dns.status.unwrap().is_err());
        raw["details"] = serde_json::json!([]);
        assert!(parse_live(&raw.to_string()).is_err());
    }
}
