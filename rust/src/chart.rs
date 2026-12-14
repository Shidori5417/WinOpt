use crate::theme::*;
use eframe::egui::*;
use std::collections::VecDeque;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};
#[derive(Default)]
pub struct Metrics {
    last: Option<(u64, u64)>,
    pub load: [Series; 3],
    pub traffic: [Series; 2],
    pub memory: String,
    pub temp: [Series; 2],
    pub cpu_hint: Option<&'static str>,
    native: Option<[Option<f64>; 3]>,
    sampled: Option<chrono::DateTime<chrono::Local>>,
}
#[derive(Default)]
pub struct Series(VecDeque<Option<f64>>);
impl Series {
    pub fn add(&mut self, value: Option<f64>) {
        self.push(value.filter(|x| x.is_finite() && *x >= 0.));
    }
    fn temperature(&mut self, value: Option<f64>) {
        self.push(value.filter(|x| (-20.0..=150.0).contains(x)));
    }
    fn push(&mut self, value: Option<f64>) {
        if self.0.len() >= 60 {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }
    pub fn value(&self) -> Option<f64> {
        self.0.back().copied().flatten()
    }
    fn range(&self) -> Option<(f64, f64)> {
        self.0
            .iter()
            .flatten()
            .map(|&x| (x, x))
            .reduce(|(lo, hi), (x, _)| (lo.min(x), hi.max(x)))
    }
    pub fn highest(&self) -> f64 {
        self.0.iter().flatten().copied().fold(1., f64::max)
    }
    pub fn tile(
        &self,
        ui: &mut Ui,
        p: Palette,
        title: &str,
        info: &str,
        c: Color32,
        scale: Option<f64>,
    ) {
        let traffic = scale.is_some();
        p.card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(bold(title, 15.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(info).size(13.).color(p.muted));
                });
            });
            let unit = if traffic { " Mbit/sn" } else { "%" };
            ui.label(
                bold(
                    self.value().map_or_else(
                        || {
                            if self.0.len() < 2 {
                                "Ölçülüyor…".into()
                            } else {
                                "Veri yok".into()
                            }
                        },
                        |v| {
                            format!(
                                "{v:.precision$}{unit}",
                                precision = if traffic { 2 } else { 1 }
                            )
                            .replace('.', ",")
                        },
                    ),
                    if self.value().is_some() { 26. } else { 19. },
                )
                .color(c),
            );
            let (r, resp) = ui.allocate_exact_size(
                vec2(
                    ui.available_width(),
                    if traffic {
                        106.
                    } else if ui.ctx().content_rect().height() < 700. {
                        34.
                    } else {
                        54.
                    },
                ),
                Sense::hover(),
            );
            let painter = ui.painter();
            let max = scale.unwrap_or(100.);
            for i in 1..=3 {
                let y = r.top() + r.height() * i as f32 / 4.;
                painter.hline(r.x_range(), y, Stroke::new(1_f32, p.border));
            }
            let step = r.width() / self.0.len().saturating_sub(1).max(1) as f32;
            let mut prev = None;
            for (i, value) in self.0.iter().rev().enumerate() {
                if let Some(n) = value {
                    let pt = pos2(
                        r.right() - step * i as f32,
                        r.bottom() - r.height() * (*n / max).min(1.) as f32,
                    );
                    if let Some(last) = prev {
                        let last: Pos2 = last;
                        painter.add(Shape::convex_polygon(
                            vec![pt, last, pos2(last.x, r.bottom()), pos2(pt.x, r.bottom())],
                            c.gamma_multiply(0.13),
                            Stroke::NONE,
                        ));
                        painter.line_segment([last, pt], Stroke::new(2_f32, c));
                    } else {
                        painter.circle_filled(pt, 3., c);
                    }
                    prev = Some(pt)
                } else {
                    prev = None
                }
            }
            if let Some(at) = resp.hover_pos() {
                let index = ((r.right() - at.x) / step).round() as usize;
                if let Some(Some(n)) = self.0.iter().rev().nth(index) {
                    resp.on_hover_text(format!("{n:.2}{unit}").replace('.', ","));
                }
            }
        });
    }
}
fn ticks() -> Option<(u64, u64)> {
    let (mut a, mut b, mut c) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    if unsafe { GetSystemTimes(&mut a, &mut b, &mut c) } == 0 {
        return None;
    }
    let t = |f: FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
    Some((t(a), t(b) + t(c)))
}
impl Metrics {
    pub fn resume(&mut self) {
        self.last = None;
        self.native = None;
        self.cpu_hint = None;
        self.sampled = None;
        for s in self.temp.iter_mut().chain(&mut self.load) {
            if s.value().is_some() {
                s.add(None);
            }
        }
        self.memory.clear();
    }
    pub fn sensors(&mut self, native: [Option<f64>; 3], fallback: [Option<f64>; 3]) {
        self.native = Some(native);
        self.load[2].add(native[0].or(fallback[0]));
        self.temp[0].temperature(crate::sensor_sources::highest_cpu(native[1], fallback[1]));
        self.temp[1].temperature(native[2].or(fallback[2]));
    }
    pub fn fallback(&mut self, fallback: [Option<f64>; 3]) {
        if let Some(native) = self.native {
            self.load[2].0.pop_back();
            for s in &mut self.temp {
                s.0.pop_back();
            }
            self.sensors(native, fallback);
        }
    }
    pub fn sample(&mut self) {
        self.sampled = Some(chrono::Local::now());
        let now = ticks();
        let load = self.last.zip(now).and_then(|((a, b), (x, y))| {
            let total = y.checked_sub(b)?;
            let busy = total.checked_sub(x.checked_sub(a)?)?;
            (total != 0).then(|| busy as f64 * 100. / total as f64)
        });
        self.load[0].add(load);
        self.last = now;
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as _,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0
            && m.ullAvailPhys <= m.ullTotalPhys
            && m.ullTotalPhys > 0
        {
            let used = (m.ullTotalPhys - m.ullAvailPhys) as f64;
            self.load[1].add(Some(used * 100. / m.ullTotalPhys as f64));
            self.memory = format!(
                "{:.1} / {:.1} GiB",
                used / 1073741824.,
                m.ullTotalPhys as f64 / 1073741824.
            )
            .replace('.', ",");
        } else {
            self.load[1].add(None);
            self.memory.clear()
        }
    }
    fn temperature_label(&self, index: usize) -> String {
        match self.temp[index].value() {
            Some(c) => format!("{c:.0} °C"),
            None if self.native.is_none() => "Ölçülüyor…".into(),
            None => "Veri yok (°C)".into(),
        }
    }
    pub fn draw(&self, ui: &mut Ui, p: Palette) {
        ui.columns(3, |cols| {
            self.load[0].tile(
                &mut cols[0],
                p,
                "İşlemci",
                &self.temperature_label(0),
                p.accent,
                None,
            );
            self.load[1].tile(&mut cols[1], p, "Bellek", &self.memory, p.purple, None);
            self.load[2].tile(
                &mut cols[2],
                p,
                "Ekran kartı",
                &self.temperature_label(1),
                p.green,
                None,
            );
        });
    }
    pub fn monitor(&self, ui: &mut Ui, p: Palette, paused: bool, slow: bool, pending: bool) {
        let stamp = self.sampled.map(|t| t.format("%H:%M:%S").to_string());
        ui.horizontal_wrapped(|ui| {
            let (status, color) = if paused {
                ("Duraklatıldı", p.warn)
            } else if stamp.is_none() {
                ("İlk ölçüm bekleniyor", p.muted)
            } else {
                ("Canlı", p.green)
            };
            ui.colored_label(color, status);
            if let Some(time) = stamp {
                ui.colored_label(p.muted, format!("•  Son ölçüm {time}"));
            }
            let interval = if slow { 3 } else { 1 };
            ui.colored_label(
                p.muted,
                format!("•  CPU ve RAM {interval} sn  •  GPU {} sn", interval * 2),
            );
        });
        ui.add_space(6.);
        self.draw(ui, p);
        ui.add_space(10.);
        ui.label(bold("Sensör sıcaklıkları", 18.));
        ui.columns(2, |cols| {
            for (i, series) in self.temp.iter().enumerate() {
                p.card().show(&mut cols[i], |ui| {
                    ui.set_min_height(74.);
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(bold(["İşlemci", "Ekran kartı"][i], 15.));
                        let text = match series.value() {
                            Some(v) => format!("{v:.1} °C").replace('.', ","),
                            None if pending && !paused => "Ölçülüyor…".into(),
                            None => "Veri yok".into(),
                        };
                        ui.label(bold(text, 19.).color(if series.value().is_some() {
                            p.accent
                        } else {
                            p.muted
                        }));
                    });
                    if let Some((lo, hi)) = series.range() {
                        ui.colored_label(
                            p.muted,
                            format!("En düşük {lo:.1} °C   •   En yüksek {hi:.1} °C")
                                .replace('.', ","),
                        );
                    } else {
                        ui.colored_label(
                            p.muted,
                            match i {
                                0 => self.cpu_hint.unwrap_or("İlk işlemci ölçümü bekleniyor."),
                                _ => "GPU sıcaklığı için sürücü desteği veya WMI sensörü gerekir.",
                            },
                        );
                    }
                });
            }
        });
        ui.add_space(6.);
        ui.colored_label(
            p.muted,
            "Son 60 örnek gösterilir. GPU kullanımı en yoğun grafik motoruna aittir.",
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temperature_labels_distinguish_missing_samples_and_zero() {
        let mut m = Metrics::default();
        assert_eq!(m.temperature_label(0), "Ölçülüyor…");
        m.sensors([None, None, Some(0.)], [None; 3]);
        assert_eq!(m.temperature_label(0), "Veri yok (°C)");
        assert_eq!(m.temperature_label(1), "0 °C");
        m.resume();
        assert_eq!(m.temperature_label(1), "Ölçülüyor…");
    }
    #[test]
    fn hotter_cpu_updates_the_current_sample_only() {
        let mut metrics = Metrics::default();
        metrics.sensors([Some(10.), Some(54.), Some(40.)], [None; 3]);
        metrics.fallback([None, Some(68.), None]);
        assert_eq!(metrics.temp[0].value(), Some(68.));
        metrics.sensors([None, Some(75.), None], [None, Some(68.), None]);
        assert_eq!(metrics.temp[0].range(), Some((68., 75.)));
        assert_eq!(metrics.temp[0].0.len(), 2);
    }
    #[test]
    fn late_fallback_updates_one_sample_without_overwriting_native_sensors() {
        let mut metrics = Metrics::default();
        metrics.sensors([None, None, Some(47.)], [None; 3]);
        metrics.fallback([Some(18.), Some(51.), Some(80.)]);
        assert_eq!(metrics.load[2].value(), Some(18.));
        assert_eq!(metrics.temp[0].value(), Some(51.));
        assert_eq!(metrics.temp[1].value(), Some(47.));
        assert_eq!(metrics.temp[0].0.len(), 1);
        metrics.fallback([None; 3]);
        assert_eq!(metrics.temp[0].range(), None);
        assert_eq!(metrics.temp[1].range(), Some((47., 47.)));
    }
    #[test]
    fn resume_breaks_chart_and_drops_pre_pause_cpu_baseline() {
        let mut metrics = Metrics {
            last: Some((123, 456)),
            ..Default::default()
        };
        metrics.sensors([Some(1.), Some(52.), None], [None; 3]);
        metrics.resume();
        metrics.fallback([Some(9.), Some(75.), Some(60.)]);
        assert!(metrics.last.is_none());
        assert!(metrics.temp[0].value().is_none());
        assert!(metrics.load[2].value().is_none());
        metrics.sensors([None, Some(41.), None], [None; 3]);
        assert_eq!(metrics.temp[0].range(), Some((41., 52.)));
        assert_eq!(metrics.temp[1].range(), None);
        for _ in 0..60 {
            metrics.sensors([None, Some(47.), None], [None; 3]);
        }
        assert_eq!(metrics.temp[0].range(), Some((47., 47.)));
    }
    #[test]
    fn missing_values_are_gaps() {
        let mut s = Series::default();
        for i in 0..100 {
            s.add(Some(i as f64));
        }
        assert_eq!(s.0.len(), 60);
        assert_eq!(s.highest(), 99.);
        s.add(Some(f64::NAN));
        assert!(s.value().is_none());
    }
}
