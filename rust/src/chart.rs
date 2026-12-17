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

const MAX_SAMPLES: usize = 60;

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

#[derive(Clone, Copy)]
struct PlotSpec<'a> {
    min: f64,
    max: f64,
    unit: &'a str,
    precision: usize,
    show_scale_labels: bool,
}

fn format_sample(value: f64, precision: usize, unit: &str) -> String {
    format!("{value:.precision$}{unit}").replace('.', ",")
}

fn sample_index_at(x: f32, plot: Rect, len: usize) -> Option<(usize, usize, f32)> {
    if len == 0 {
        return None;
    }
    if len == 1 {
        return Some((0, 0, plot.right()));
    }
    let step = plot.width() / (len - 1) as f32;
    let idx = ((x - plot.left()) / step)
        .round()
        .clamp(0., (len - 1) as f32) as usize;
    let rev = (len - 1) - idx;
    Some((idx, rev, plot.left() + step * idx as f32))
}

impl Series {
    pub fn add(&mut self, value: Option<f64>) {
        self.push(value.filter(|x| x.is_finite() && *x >= 0.));
    }

    fn temperature(&mut self, value: Option<f64>) {
        self.push(value.filter(|x| (-20.0..=150.0).contains(x)));
    }

    fn push(&mut self, value: Option<f64>) {
        if self.0.len() >= MAX_SAMPLES {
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

    fn peak_present(&self) -> Option<f64> {
        self.0.iter().flatten().copied().reduce(f64::max)
    }

    fn plot(&self, ui: &mut Ui, p: Palette, c: Color32, height: f32, spec: PlotSpec<'_>) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let bg = p.bg.gamma_multiply(0.55);
        let painter = ui.painter();
        painter.rect_filled(r, 5., bg);
        painter.rect_stroke(
            r,
            5.,
            Stroke::new(1_f32, p.border.gamma_multiply(0.75)),
            StrokeKind::Inside,
        );

        let plot = r.shrink2(vec2(5., 5.));
        if !plot.is_positive() {
            return;
        }
        let clipped = painter.with_clip_rect(r.shrink(1.));
        let span = (spec.max - spec.min).max(0.001);
        let y_for = |val: f64| -> f32 {
            let norm = ((val - spec.min) / span).clamp(0., 1.) as f32;
            plot.bottom() - plot.height() * norm
        };

        for frac in [0.25_f32, 0.5, 0.75] {
            let y = plot.top() + plot.height() * frac;
            clipped.hline(
                plot.x_range(),
                y,
                Stroke::new(1_f32, p.border.gamma_multiply(0.45)),
            );
        }

        if spec.show_scale_labels && height >= 80. {
            let mid = (spec.min + spec.max) * 0.5;
            clipped.text(
                pos2(plot.left() + 2., plot.top() + 1.),
                Align2::LEFT_TOP,
                format_sample(spec.max, spec.precision, ""),
                FontId::proportional(10.5),
                p.muted.gamma_multiply(0.85),
            );
            clipped.text(
                pos2(plot.left() + 2., plot.center().y - 2.),
                Align2::LEFT_BOTTOM,
                format_sample(mid, spec.precision, ""),
                FontId::proportional(10.5),
                p.muted.gamma_multiply(0.75),
            );
        }

        let len = self.0.len();
        if len == 0 {
            clipped.text(
                plot.center(),
                Align2::CENTER_CENTER,
                "Henüz örnek yok",
                FontId::proportional(11.5),
                p.muted,
            );
            return;
        }

        let x_for = |idx: usize| -> f32 {
            if len == 1 {
                plot.right()
            } else {
                plot.left() + plot.width() * idx as f32 / (len - 1) as f32
            }
        };

        let mut segments: Vec<Vec<Pos2>> = Vec::new();
        let mut current: Vec<Pos2> = Vec::new();
        let mut last_valid: Option<(usize, Pos2)> = None;
        for (idx, value) in self.0.iter().enumerate() {
            if let Some(v) = value {
                let pt = pos2(x_for(idx), y_for(*v));
                current.push(pt);
                last_valid = Some((idx, pt));
            } else if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            segments.push(current);
        }

        let fill_top = c.gamma_multiply(0.22);
        let fill_bottom = c.gamma_multiply(0.01);
        for seg in segments {
            if seg.len() >= 2 {
                let mut mesh = Mesh::default();
                for pair in seg.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let base = mesh.vertices.len() as u32;
                    mesh.colored_vertex(a, fill_top);
                    mesh.colored_vertex(b, fill_top);
                    mesh.colored_vertex(pos2(a.x, plot.bottom()), fill_bottom);
                    mesh.colored_vertex(pos2(b.x, plot.bottom()), fill_bottom);
                    mesh.add_triangle(base, base + 1, base + 3);
                    mesh.add_triangle(base, base + 3, base + 2);
                }
                clipped.add(Shape::mesh(mesh));
                clipped.add(Shape::line(seg, Stroke::new(1.75_f32, c)));
            } else if let Some(&pt) = seg.first() {
                clipped.circle_filled(pt, 2.5, c);
            }
        }

        if let Some((idx, pt)) = last_valid
            && idx + 1 == len
        {
            clipped.circle_filled(pt, 4.5, c.gamma_multiply(0.22));
            clipped.circle_filled(pt, 2.2, c);
        }

        if let Some(at) = resp.hover_pos()
            && let Some((idx, rev, sample_x)) = sample_index_at(at.x, plot, len)
        {
            let hovered = self.0[idx];
            let line_color = if hovered.is_some() {
                p.fg.gamma_multiply(0.38)
            } else {
                p.muted.gamma_multiply(0.35)
            };
            clipped.vline(sample_x, plot.y_range(), Stroke::new(1_f32, line_color));

            if let Some(val) = hovered {
                let pt = pos2(sample_x, y_for(val));
                clipped.hline(
                    plot.x_range(),
                    pt.y,
                    Stroke::new(1_f32, c.gamma_multiply(0.24)),
                );
                clipped.circle_filled(pt, 4.8, p.panel);
                clipped.circle_stroke(pt, 4.8, Stroke::new(1.75_f32, c));
                clipped.circle_filled(pt, 2.1, c);
            }

            resp.on_hover_ui(|ui| {
                ui.set_min_width(105.);
                let age = if rev == 0 {
                    "Son örnek".to_owned()
                } else {
                    format!("{rev} örnek önce")
                };
                ui.label(RichText::new(age).size(11.5).color(p.muted));
                ui.horizontal(|ui| {
                    let (dot_rect, _) = ui.allocate_exact_size(vec2(7., 12.), Sense::hover());
                    ui.painter().circle_filled(
                        dot_rect.center(),
                        3.,
                        if hovered.is_some() { c } else { p.muted },
                    );
                    let text = hovered.map_or_else(
                        || "Veri yok".to_owned(),
                        |v| format_sample(v, spec.precision, spec.unit),
                    );
                    ui.label(bold(text, 13.5).color(if hovered.is_some() {
                        p.fg
                    } else {
                        p.muted
                    }));
                });
            });
        }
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
        let compact = ui.ctx().content_rect().height() < 700.;
        Frame::new()
            .fill(p.panel)
            .inner_margin(Margin::symmetric(
                12,
                if compact && !traffic { 8 } else { 10 },
            ))
            .stroke(Stroke::new(1_f32, p.border))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(7., 14.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3., c);
                    ui.label(bold(title, 13.5).color(p.fg));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            Label::new(RichText::new(info).size(12.5).color(p.muted)).truncate(),
                        );
                    });
                });

                let (unit, precision) = if traffic { (" Mbit/sn", 2) } else { ("%", 1) };
                ui.horizontal(|ui| {
                    match self.value() {
                        Some(v) => {
                            let size = if compact && !traffic { 20. } else { 23. };
                            ui.label(bold(format_sample(v, precision, unit), size).color(p.fg));
                        }
                        None => {
                            let label = if self.0.len() < 2 {
                                "Ölçülüyor…"
                            } else {
                                "Veri yok"
                            };
                            ui.label(bold(label, 16.).color(p.muted));
                        }
                    }
                    if !traffic && let Some(peak) = self.peak_present() {
                        ui.with_layout(Layout::right_to_left(Align::BOTTOM), |ui| {
                            ui.label(
                                RichText::new(format!("Zirve {}", format_sample(peak, 0, "%")))
                                    .size(11.5)
                                    .color(p.muted),
                            );
                        });
                    }
                });

                let chart_height = if traffic {
                    114.
                } else if compact {
                    38.
                } else {
                    54.
                };
                self.plot(
                    ui,
                    p,
                    c,
                    chart_height,
                    PlotSpec {
                        min: 0.,
                        max: scale.unwrap_or(100.).max(0.01),
                        unit,
                        precision,
                        show_scale_labels: traffic,
                    },
                );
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
        let compact = ui.ctx().content_rect().height() < 700.;
        let stamp = self.sampled.map(|t| t.format("%H:%M:%S").to_string());
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1_f32, p.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let (status, color) = if paused {
                        ("Duraklatıldı", p.warn)
                    } else if stamp.is_none() {
                        ("İlk ölçüm bekleniyor", p.muted)
                    } else {
                        ("Canlı", p.green)
                    };
                    let (dot, _) = ui.allocate_exact_size(vec2(8., 14.), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, color);
                    ui.label(bold(status, 13.).color(p.fg));
                    if let Some(time) = stamp {
                        ui.colored_label(p.muted, format!("·  Son ölçüm {time}"));
                    }
                    let interval = if slow { 3 } else { 1 };
                    ui.colored_label(
                        p.muted,
                        format!("·  CPU/RAM {interval} sn  ·  GPU {} sn", interval * 2),
                    );
                });
            });

        ui.add_space(6.);
        self.draw(ui, p);
        ui.add_space(if compact { 6. } else { 10. });

        ui.label(bold("Sensör sıcaklıkları", 16.));
        ui.columns(2, |cols| {
            for (i, series) in self.temp.iter().enumerate() {
                let accent = if i == 0 { p.accent } else { p.green };
                Frame::new()
                    .fill(p.panel)
                    .stroke(Stroke::new(1_f32, p.border))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(12, if compact { 8 } else { 10 }))
                    .show(&mut cols[i], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (dot, _) = ui.allocate_exact_size(vec2(7., 14.), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 3., accent);
                            ui.label(bold(["İşlemci", "Ekran kartı"][i], 13.5).color(p.fg));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let text = match series.value() {
                                    Some(v) => format_sample(v, 1, " °C"),
                                    None if pending && !paused => "Ölçülüyor…".into(),
                                    None => "Veri yok".into(),
                                };
                                ui.label(bold(text, 16.).color(if series.value().is_some() {
                                    p.fg
                                } else {
                                    p.muted
                                }));
                            });
                        });

                        if let Some((lo, hi)) = series.range() {
                            let min_bound = (lo - 5.).floor().max(0.);
                            let max_bound = (hi + 5.).ceil().max(min_bound + 10.);
                            series.plot(
                                ui,
                                p,
                                accent,
                                if compact { 32. } else { 44. },
                                PlotSpec {
                                    min: min_bound,
                                    max: max_bound,
                                    unit: " °C",
                                    precision: 1,
                                    show_scale_labels: false,
                                },
                            );
                            ui.label(
                                RichText::new(
                                    format!("En düşük {lo:.1} °C  ·  En yüksek {hi:.1} °C")
                                        .replace('.', ","),
                                )
                                .size(12.)
                                .color(p.muted),
                            );
                        } else {
                            ui.add_space(4.);
                            ui.label(
                                RichText::new(match i {
                                    0 => self.cpu_hint.unwrap_or("İlk işlemci ölçümü bekleniyor."),
                                    _ => "GPU sıcaklığı için sürücü desteği veya WMI sensörü gerekir.",
                                })
                                .size(12.5)
                                .color(p.muted),
                            );
                        }
                    });
            }
        });
        ui.add_space(4.);
        ui.label(
            RichText::new(
                "Son 60 örnek gösterilir. GPU kullanımı en yoğun grafik motoruna aittir.",
            )
            .size(12.5)
            .color(p.muted),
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

    #[test]
    fn hover_index_maps_plot_edges_and_zero_samples() {
        let plot = Rect::from_min_max(pos2(10., 0.), pos2(110., 50.));
        assert_eq!(sample_index_at(10., plot, 0), None);
        assert_eq!(sample_index_at(50., plot, 1), Some((0, 0, 110.)));
        assert_eq!(sample_index_at(10., plot, 6), Some((0, 5, 10.)));
        assert_eq!(sample_index_at(110., plot, 6), Some((5, 0, 110.)));
        assert_eq!(sample_index_at(50., plot, 6), Some((2, 3, 50.)));
        assert_eq!(format_sample(0., 1, "%"), "0,0%");
    }
}
