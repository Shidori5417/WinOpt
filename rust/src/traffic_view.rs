//! Native network counters captured off the render thread. Only one request
//! may be in flight, even on a heavily loaded machine.
use crate::{
    chart::Series,
    interfaces::{addresses, choose, interfaces, rate, text},
    theme::*,
};
use eframe::egui::*;
use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2;
struct Sample {
    when: Instant,
    rows: Result<Vec<MIB_IF_ROW2>, String>,
    config: Option<Result<addresses::Config, String>>,
}
struct Worker {
    send: SyncSender<bool>,
    rx: Receiver<Sample>,
}
impl Worker {
    fn start(ctx: &Context) -> Self {
        let (send, requests) = mpsc::sync_channel::<bool>(1);
        let (answers, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(refresh) = requests.recv() {
                let rows = interfaces();
                let when = Instant::now();
                let config = refresh.then(addresses::adapters);
                if answers.send(Sample { when, rows, config }).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { send, rx }
    }
}
#[derive(Default)]
pub struct Traffic {
    worker: Option<Worker>,
    waiting: bool,
    last: Option<Instant>,
    prev: Option<(Instant, Box<MIB_IF_ROW2>)>,
    reset_sample: bool,
    selected: String,
    active: String,
    adapters: Vec<String>,
    peak: [f64; 2],
    bytes: [u64; 2],
    link: u64,
    config: addresses::Config,
    config_error: Option<String>,
    configured: Option<Instant>,
    id: Option<u64>,
    model: String,
}
impl Traffic {
    pub fn suspend(&mut self) {
        self.reset_sample = true;
        self.worker = None;
        self.configured = None;
        self.waiting = false;
    }
    pub fn snapshot(
        &self,
        chosen: &str,
    ) -> Option<crate::interfaces::adapter_snapshot::Snapshot<'_>> {
        if self.active.is_empty() || self.selected != chosen || self.config_error.is_some() {
            return None;
        }
        let (_, row) = self.prev.as_ref()?;
        crate::interfaces::adapter_snapshot::snapshot(row, &self.config)
    }
    fn update(&mut self, when: Instant, row: MIB_IF_ROW2, lines: &mut [Series; 2]) {
        // SAFETY: InterfaceLuid.Value is a fully initialized u64.
        let id = unsafe { row.InterfaceLuid.Value };
        if self.id.is_some_and(|prev| prev != id) {
            self.prev = None;
            self.peak = [0.; 2];
            self.bytes = [0; 2];
            *lines = Default::default();
        }
        self.id = Some(id);
        self.model = text(&row.Description);
        self.active = text(&row.Alias);
        self.link = if row.ReceiveLinkSpeed == u64::MAX {
            0
        } else {
            row.ReceiveLinkSpeed / 1_000_000
        };
        if std::mem::take(&mut self.reset_sample) {
            self.prev = None;
        }
        if let Some((start, prior)) = self.prev.take() {
            let secs = when.saturating_duration_since(start).as_secs_f64();
            if let Some((down, up)) = rate(&prior, &row, secs).filter(|_| secs < 10.) {
                let delta = [
                    row.InOctets - prior.InOctets,
                    row.OutOctets - prior.OutOctets,
                ];
                for (k, value) in [down, up].into_iter().enumerate() {
                    lines[k].add(Some(value));
                    self.peak[k] = self.peak[k].max(value);
                    self.bytes[k] = self.bytes[k].saturating_add(delta[k]);
                }
            } else {
                *lines = Default::default();
                self.peak = [0.; 2];
                self.bytes = [0; 2];
            }
        }
        self.prev = Some((when, Box::new(row)));
    }
    pub fn poll(
        &mut self,
        ctx: &Context,
        chosen: &str,
        slow: bool,
        lines: &mut [Series; 2],
        error: &mut String,
    ) {
        if chosen != self.selected {
            self.configured = None;
            self.id = None;
            self.selected = chosen.to_owned();
            self.prev = None;
            self.last = None;
            self.active.clear();
            self.peak = [0.; 2];
            self.bytes = [0; 2];
            *lines = Default::default();
        }
        let interval = Duration::from_secs(if slow { 3 } else { 1 });
        let worker = self.worker.get_or_insert_with(|| Worker::start(ctx));
        if let Ok(Sample {
            when,
            rows: sample,
            config,
        }) = worker.rx.try_recv()
        {
            if let Some(config) = config {
                self.configured = Some(when);
                match config {
                    Ok(map) => {
                        self.config = map;
                        self.config_error = None;
                    }
                    Err(e) => {
                        self.config.clear();
                        self.config_error = Some(e);
                    }
                }
            }
            self.waiting = false;
            self.last = Some(when);
            let result = sample.and_then(|rows| {
                self.adapters = rows.iter().map(|r| text(&r.Alias)).collect();
                choose(&rows, (!chosen.is_empty()).then_some(chosen), false)
            });
            match result {
                Ok(row) if row.OperStatus == 1 => {
                    error.clear();
                    self.update(when, row, lines);
                }
                result => {
                    *error = result
                        .err()
                        .unwrap_or_else(|| "Bağdaştırıcı bağlı değil.".into());
                    self.active.clear();
                    self.prev = None;
                    for line in lines {
                        line.add(None)
                    }
                    ctx.request_repaint_after(interval);
                    return;
                }
            }
        }
        let delay = self.last.map_or(Duration::ZERO, |start| {
            interval.saturating_sub(start.elapsed())
        });
        if !self.waiting
            && delay.is_zero()
            && let Some(w) = &self.worker
        {
            self.waiting = w
                .send
                .try_send(
                    self.configured
                        .is_none_or(|at| at.elapsed() >= Duration::from_secs(15)),
                )
                .is_ok();
        }
        ctx.request_repaint_after(if self.waiting { interval } else { delay });
    }
    pub fn controls(&mut self, ui: &mut Ui, p: Palette, chosen: &mut String) {
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("adapter")
                .width(210.)
                .selected_text(if chosen.is_empty() {
                    "Otomatik"
                } else {
                    chosen.as_str()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(chosen, String::new(), "Otomatik");
                    for name in &self.adapters {
                        ui.selectable_value(chosen, name.clone(), name);
                    }
                });
            if !self.active.is_empty() && self.selected == *chosen {
                ui.colored_label(
                    p.muted,
                    format!("{}    •    {} Mbit/sn bağlantı", self.active, self.link),
                );
            }
            if ui.small_button("Yenile").clicked() {
                self.configured = None;
                self.last = None;
            }
        });
        if !self.active.is_empty() && self.selected == *chosen {
            ui.collapsing("Bağdaştırıcı bilgileri", |ui| {
                ui.label(&self.model);
                if let Some(e) = &self.config_error {
                    ui.colored_label(p.warn, e);
                } else if let Some(c) = self.id.and_then(|id| self.config.get(&id)) {
                    for (title, items) in [
                        ("IP", &c.addresses),
                        ("Ağ geçidi", &c.gateways),
                        ("DNS", &c.dns),
                    ] {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(p.muted, title);
                            ui.label(if items.is_empty() {
                                "Yok".into()
                            } else {
                                items.join(", ")
                            });
                        });
                    }
                } else {
                    ui.colored_label(p.muted, "IP yapılandırması okunamadı.");
                }
            });
        }
    }
    pub fn summary(&self, ui: &mut Ui, p: Palette) {
        ui.columns(2, |cols| {
            for (k, col) in cols.iter_mut().enumerate() {
                col.colored_label(
                    p.muted,
                    format!(
                        "Zirve {:.2} Mbit/sn   •   Toplam {:.2} MiB",
                        self.peak[k],
                        self.bytes[k] as f64 / 1048576.
                    )
                    .replace('.', ","),
                );
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_uses_the_displayed_adapter_even_when_paused() {
        let mut traffic = Traffic::default();
        let mut lines = Default::default();
        let start = Instant::now();
        let mut row = MIB_IF_ROW2 {
            OperStatus: 1,
            Type: 6,
            ReceiveLinkSpeed: u64::MAX,
            ..Default::default()
        };
        row.Alias[0] = b'A' as u16;
        row.InterfaceLuid.Value = 17;
        traffic.config.insert(
            17,
            addresses::Addresses {
                dns: vec!["192.0.2.1".into()],
                ..Default::default()
            },
        );
        traffic.update(start, row, &mut lines);
        traffic.suspend();
        let data = serde_json::to_value(traffic.snapshot("").unwrap()).unwrap();
        assert_eq!(data["Name"], "A");
        assert_eq!(data["Dns"][0], "192.0.2.1");
        assert_eq!(data["LinkMbps"], 0);
        assert!(traffic.snapshot("B").is_none());
        row.InOctets = 500;
        traffic.update(start + Duration::from_secs(1), row, &mut lines);
        assert_eq!(traffic.bytes, [0, 0]);
        row.InterfaceLuid.Value = 18;
        traffic.update(start + Duration::from_secs(2), row, &mut lines);
        assert!(traffic.snapshot("").is_none());
    }
    #[test]
    fn changing_connections_clears_old_statistics() {
        let mut t = Traffic::default();
        let mut lines = Default::default();
        let start = Instant::now();
        let mut row = MIB_IF_ROW2 {
            OperStatus: 1,
            ..Default::default()
        };
        t.update(start, row, &mut lines);
        row.InOctets = 125000;
        row.OutOctets = 250000;
        t.update(start + Duration::from_secs(1), row, &mut lines);
        assert_eq!(t.peak, [1., 2.]);
        assert_eq!(t.bytes, [125000, 250000]);
        row.InterfaceLuid.Value = 17;
        t.update(start + Duration::from_secs(2), row, &mut lines);
        assert_eq!(t.bytes, [0, 0]);
        assert_eq!(lines[0].value(), None);
    }
}
