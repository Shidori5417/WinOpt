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
    pub temp: [Option<f64>; 2],
}
#[derive(Default)]
pub struct Series(VecDeque<Option<f64>>);
impl Series {
    pub fn add(&mut self, value: Option<f64>) {
        if self.0.len() >= 60 {
            self.0.pop_front();
        }
        self.0
            .push_back(value.filter(|x| x.is_finite() && *x >= 0.));
    }
    pub fn value(&self) -> Option<f64> {
        self.0.back().copied().flatten()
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
                    self.value().map_or("—".into(), |v| {
                        format!(
                            "{v:.precision$}{unit}",
                            precision = if traffic { 2 } else { 1 }
                        )
                        .replace('.', ",")
                    }),
                    29.,
                )
                .color(c),
            );
            let (r, resp) = ui.allocate_exact_size(
                vec2(ui.available_width(), if traffic { 106. } else { 64. }),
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
                    resp.on_hover_text(format!("{n:.2}{unit}"));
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
    pub fn sample(&mut self) {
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
                "{:.1} / {:.1} GB",
                used / 1073741824.,
                m.ullTotalPhys as f64 / 1073741824.
            )
            .replace('.', ",");
        } else {
            self.load[1].add(None);
            self.memory.clear()
        }
    }
    pub fn draw(&self, ui: &mut Ui, p: Palette) {
        let temp = |n: Option<f64>| n.map_or("".into(), |v| format!("{v:.0} °C"));
        ui.columns(3, |cols| {
            self.load[0].tile(
                &mut cols[0],
                p,
                "İşlemci",
                &temp(self.temp[0]),
                p.accent,
                None,
            );
            self.load[1].tile(&mut cols[1], p, "Bellek", &self.memory, p.purple, None);
            self.load[2].tile(
                &mut cols[2],
                p,
                "Ekran kartı",
                &temp(self.temp[1]),
                p.green,
                None,
            );
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
