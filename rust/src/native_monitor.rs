//! WinOpt UI presentation of the desktop's native samplers.
use crate::{chart::Metrics, gpu::Worker};
use std::{collections::VecDeque, time::Instant};
use winopt_ui::{
    Color, Rect,
    controls::{Control, Ui, contains},
    motion::mix,
};

const LIMIT: usize = 60;

#[derive(Default)]
struct History(VecDeque<Option<f64>>);

impl History {
    fn push(&mut self, value: Option<f64>) {
        if self.0.len() == LIMIT {
            self.0.pop_front();
        }
        self.0
            .push_back(value.filter(|v| (0.0..=100.0).contains(v)));
    }

    fn draw(&self, ui: &mut Ui<'_>, area: Rect, title: &str, detail: &str, color: Color) {
        let [l, t, r, b] = area;
        let style = ui.style;
        let c = &mut *ui.canvas;
        c.rounded_rect(area, 12., style.surface);
        c.circle([l + 19., t + 22.], 4., color);
        c.label(
            [l + 32., t + 4., l + 158., t + 40.],
            title,
            16.,
            true,
            style.text,
        );
        let [x, y, end, bottom] = [l + 18., t + 47., r - 18., b - 14.];
        let dx = (end - x) / (LIMIT - 1) as f32;
        let start = LIMIT - self.0.len();
        let hover = ui
            .input
            .pointer
            .filter(|_| contains(ui.input.pointer, [x, y, end, bottom]))
            .map(|[px, _]| ((px - x) / dx).round() as usize)
            .and_then(|slot| slot.checked_sub(start));
        let index = hover.unwrap_or_else(|| self.0.len().saturating_sub(1));
        let status = if hover.is_some() && index + 1 < self.0.len() {
            format!("{} ölçüm önce", self.0.len() - index - 1)
        } else {
            detail.to_owned()
        };
        let value = self
            .0
            .get(index)
            .copied()
            .flatten()
            .map(|v| format!("%{v:.1}").replace('.', ","))
            .unwrap_or_else(|| "—".into());
        c.label(
            [l + 160., t + 4., r - 116., t + 40.],
            status,
            14.,
            false,
            style.muted,
        );
        c.label([r - 97., t + 3., r - 10., t + 41.], value, 20., true, color);
        for fraction in [0., 0.5, 1.] {
            let row = y + (bottom - y) * fraction;
            c.line([x, row], [end, row], 1., style.edge);
        }
        let mut prev = None;
        for (idx, sample) in self.0.iter().enumerate() {
            let px = x + (idx + start) as f32 * dx;
            if Some(idx) == hover {
                c.line([px, y], [px, bottom], 1., style.muted);
            }
            let Some(v) = sample else {
                prev = None;
                continue;
            };
            let p = [px, bottom - (bottom - y) * (*v as f32 / 100.)];
            if let Some(last) = prev {
                c.line(last, p, 2., color);
            } else {
                c.circle(p, 2., color);
            }
            if idx == index {
                c.circle(p, 4., color);
            }
            prev = Some(p);
        }
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    pause: Control,
    paused: bool,
    metrics: Metrics,
    series: [History; 3],
    due: f64,
    worker: Option<Worker>,
    since: Option<Instant>,
    sensors_due: f64,
    sensor_expiry: Option<f64>,
    temperatures: [Option<f64>; 2],
}
impl Monitor {
    pub fn leave(&mut self) {
        self.metrics.resume();
        self.due = 0.;
        self.sensors_due = 0.;
        self.sensor_expiry = None;
        self.since = None;
    }

    fn tick(&mut self, now: f64) {
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.temperatures = [None; 2];
            for s in &mut self.series {
                if !s.0.is_empty() {
                    s.push(None);
                }
            }
        }
        self.metrics.sample();
        for (s, value) in self.series[..2].iter_mut().zip(&self.metrics.load) {
            s.push(value.value());
        }
        // The shared worker needs a notification context. This renderer polls the
        // bounded result channel at the regular sampling deadline instead.
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::new(&Default::default()));
        if let Some(result) = worker.read()
            && Some(result.requested) >= self.since
            && result.requested.elapsed().as_secs() < 4
        {
            self.series[2].push(result.usage);
            self.temperatures = [result.cpu.ok(), result.gpu];
            self.sensor_expiry = Some(now + 4.);
        } else if self.sensor_expiry.is_some_and(|deadline| now >= deadline) {
            self.series[2].push(None);
            self.temperatures = [None; 2];
            self.sensor_expiry = None;
        }
        if now >= self.sensors_due {
            worker.request();
            self.sensors_due = now + 2.;
        }
        self.due = now + 1.;
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) {
        let style = ui.style;
        ui.canvas.label(
            [l, t, r - 145., t + 43.],
            "Canlı izleme",
            27.,
            true,
            style.text,
        );
        if ui.button(
            &mut self.pause,
            10,
            [r - 136., t + 3., r, t + 43.],
            if self.paused { "Devam et" } else { "Duraklat" },
        ) {
            self.paused = !self.paused;
            if !self.paused {
                self.leave();
            }
        }
        if !self.paused {
            if ui.now >= self.due {
                self.tick(ui.now);
            }
            ui.canvas.request_repaint_after(((self.due-ui.now)*1000.).ceil().clamp(1.,1000.) as u32);
        }
        let caption = if self.paused {
            "Duraklatıldı    /    Son 60 ölçüm"
        } else {
            "Son 60 ölçüm    /    CPU ve RAM 1 sn    /    GPU 2 sn"
        };
        ui.canvas
            .label([l, t + 44., r, t + 72.], caption, 14., false, style.muted);
        let height = (b - t - 98.) / 3.;
        let dark = ui.input.dark;
        let green = if dark {
            [0.34, 0.86, 0.72, 1.]
        } else {
            [0.03, 0.47, 0.37, 1.]
        };
        let temp = |v: Option<f64>| {
            v.filter(|n| (-20.0..=150.).contains(n))
                .map(|n| format!("{n:.0} °C"))
                .unwrap_or_default()
        };
        for (idx, (name, detail, color)) in [
            ("İşlemci", temp(self.temperatures[0]), style.accent),
            ("Bellek", self.metrics.memory.clone(), green),
            (
                "Ekran kartı",
                temp(self.temperatures[1]),
                mix(
                    style.accent,
                    if dark {
                        [1., 0.55, 0.99, 1.]
                    } else {
                        [0.55, 0.1, 0.7, 1.]
                    },
                    0.65,
                ),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let top = t + 78. + idx as f32 * (height + 10.);
            self.series[idx].draw(ui, [l, top, r, top + height], name, &detail, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_keeps_zero_and_gaps_and_stays_bounded() {
        let mut h = History::default();
        for _ in 0..100 {
            h.push(Some(5.));
        }
        h.push(Some(0.));
        h.push(Some(f64::NAN));
        h.push(None);
        assert_eq!(h.0.len(), LIMIT);
        assert_eq!(h.0[LIMIT - 3], Some(0.));
        assert_eq!(h.0[LIMIT - 2], None);
        assert_eq!(h.0.back(), Some(&None));
    }
    #[test]
    fn leaving_invalidates_sampler_and_keeps_paused_graph() {
        let mut m = Monitor {
            paused: true,
            due: 42.,
            since: Some(Instant::now()),
            ..Default::default()
        };
        m.series[0].push(Some(42.));
        m.leave();
        assert!(m.since.is_none() && m.paused);
        assert_eq!(m.due, 0.);
        assert_eq!(m.series[0].0.back(), Some(&Some(42.)));
    }
}
