//! WinOpt UI presentation of the desktop's native samplers.
use crate::{chart::Metrics, gpu::Worker};
use std::{collections::VecDeque, time::Instant};
use winopt_ui::{
    Color, Rect,
    controls::{Control, Ui, contains},
    motion::mix,
};

const LIMIT: usize = 60;
fn current_request(since: Option<Instant>, requested: Instant) -> bool {
    since.is_some_and(|start| requested >= start)
}

struct SensorSample {
    age: f64,
    load: Option<f64>,
    temperatures: [Option<f64>; 2],
}

#[derive(Default)]
struct History {
    samples: VecDeque<Option<f64>>,
    summary: String,
}

impl History {
    fn push(&mut self, value: Option<f64>) {
        if self.samples.len() == LIMIT {
            self.samples.pop_front();
        }
        self.samples
            .push_back(value.filter(|v| (0.0..=100.0).contains(v)));
        // Recompute on sampling only. A gap is neither zero load nor a reading.
        let mut valid = self.samples.iter().flatten().copied();
        self.summary = if let Some(first) = valid.next() {
            let (mut low, mut sum, mut high, mut count) = (first, first, first, 1);
            for v in valid {
                low = low.min(v);
                sum += v;
                high = high.max(v);
                count += 1;
            }
            let avg = sum / f64::from(count);
            format!("Min %{low:.1}    Ort %{avg:.1}    Maks %{high:.1}    ·    {count} ölçüm")
                .replace('.', ",")
        } else {
            String::new()
        };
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
        let stacked = r - l < 690.;
        let stats = if stacked {
            [l + 18., t + 33., r - 12., t + 54.]
        } else {
            [r - 455., t + 4., r - 106., t + 40.]
        };
        if !self.summary.is_empty() {
            c.label(stats, &self.summary, 13., false, style.muted);
        }
        let plot_top = if stacked { 60. } else { 47. };
        let [x, y, end, bottom] = [l + 18., t + plot_top, r - 18., b - 14.];
        let dx = (end - x) / (LIMIT - 1) as f32;
        let start = LIMIT - self.samples.len();
        let hover = ui
            .input
            .pointer
            .filter(|_| contains(ui.input.pointer, [x, y, end, bottom]))
            .map(|[px, _]| ((px - x) / dx).round() as usize)
            .and_then(|slot| slot.checked_sub(start));
        let index = hover.unwrap_or_else(|| self.samples.len().saturating_sub(1));
        let status = if hover.is_some() && index + 1 < self.samples.len() {
            format!("{} ölçüm önce", self.samples.len() - index - 1)
        } else {
            detail.to_owned()
        };
        let value = self
            .samples
            .get(index)
            .copied()
            .flatten()
            .map(|v| format!("%{v:.1}").replace('.', ","))
            .unwrap_or_else(|| "—".into());
        c.label(
            [
                l + 136.,
                t + 4.,
                if stacked { r - 116. } else { stats[0] - 6. },
                t + 40.,
            ],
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
        for (idx, sample) in self.samples.iter().enumerate() {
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
    reset: Control,
    pause: Control,
    paused: bool,
    power: Control,
    low_power: bool,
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
    pub fn with_power_saver(low_power: bool) -> Self {
        Self {
            low_power,
            ..Default::default()
        }
    }
    fn interval(&self) -> f64 {
        if self.low_power { 3. } else { 1. }
    }

    fn reschedule(&mut self, now: f64) {
        // Preserve the CPU baseline and in-flight GPU reading across cadence changes.
        let interval = self.interval();
        self.due = self.due.min(now + interval);
        self.sensors_due = self.sensors_due.min(now + 2. * interval);
        if let Some(expiry) = &mut self.sensor_expiry {
            *expiry = expiry.min(now + 4. * interval);
        }
    }
    pub fn leave(&mut self) {
        // Disconnect both channels. Never wait for a slow driver on the UI thread.
        self.worker = None;
        self.invalidate_sampling();
    }

    fn invalidate_sampling(&mut self) {
        self.due = 0.;
        self.sensors_due = 0.;
        self.sensor_expiry = None;
        self.since = None;
    }

    fn reset_history(&mut self) {
        // Reuse the bounded worker even on repeated resets. The next tick establishes
        // a new request cutoff before draining any in-flight sensor responses.
        self.invalidate_sampling();
        self.metrics = Metrics::default();
        self.series = Default::default();
        self.temperatures = [None; 2];
    }

    fn update_sensors(&mut self, now: f64, sample: Option<SensorSample>) {
        let ttl = self.interval() * 4.;
        if let Some(SensorSample {
            age,
            load,
            temperatures,
        }) = sample
            && (0.0..ttl).contains(&age)
        {
            self.series[2].push(load);
            self.temperatures = temperatures;
            // Expiry is relative to the request, not the time the UI reads it.
            self.sensor_expiry = Some(now + (ttl - age));
        } else if self.sensor_expiry.is_some_and(|deadline| now >= deadline) {
            self.series[2].push(None);
            self.temperatures = [None; 2];
            self.sensor_expiry = None;
        }
    }

    fn tick(&mut self, now: f64) {
        if self.since.is_some() && now - self.due > self.interval() * 2. {
            // After a minimized window or system sleep, don't graph a CPU average
            // spanning the idle period or accept a sensor reply from before it.
            self.leave();
        }
        if self.since.is_none() {
            self.metrics.resume();
            self.since = Some(Instant::now());
            self.temperatures = [None; 2];
            for s in &mut self.series {
                if !s.samples.is_empty() {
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
        let since = self.since;
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::new(&Default::default()));
        let sample = worker
            .read()
            .filter(|result| current_request(since, result.requested))
            .map(|result| SensorSample {
                age: result.requested.elapsed().as_secs_f64(),
                load: result.usage,
                temperatures: [result.cpu.ok(), result.gpu],
            });
        if now >= self.sensors_due {
            worker.request();
            self.sensors_due = now + self.interval() * 2.;
        }
        self.update_sensors(now, sample);
        self.due = now + self.interval();
    }

    pub fn draw(&mut self, ui: &mut Ui<'_>, [l, t, r, b]: Rect) {
        let style = ui.style;
        let narrow = r - l < 670.;
        let reset_rect = if narrow {
            [r - 148., t + 48., r, t + 80.]
        } else {
            [r - 484., t + 3., r - 336., t + 43.]
        };
        ui.canvas.label(
            [l, t, if narrow { r - 330. } else { r - 490. }, t + 43.],
            "Canlı izleme",
            if r - l < 500. { 22. } else { 27. },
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
            self.leave();
            ui.canvas.request_repaint_after(1);
        }
        let previous = self.low_power;
        ui.toggle(
            &mut self.power,
            11,
            [r - 324., t + 3., r - 148., t + 43.],
            "Düşük güç",
            &mut self.low_power,
        );
        if previous != self.low_power {
            self.reschedule(ui.now);
            ui.canvas.request_repaint_after(1);
        }
        if ui.button(&mut self.reset, 12, reset_rect, "Geçmişi sıfırla") {
            self.reset_history();
            ui.canvas.request_repaint_after(1);
        }
        if !self.paused {
            if ui.now >= self.due {
                self.tick(ui.now);
            }
            ui.canvas
                .request_repaint_after(((self.due - ui.now) * 1000.).ceil().max(1.) as u32);
        }
        let caption = if self.paused {
            "Duraklatıldı    /    Son 60 ölçüm"
        } else if self.low_power {
            "Son 60 ölçüm    /    CPU ve RAM 3 sn    /    GPU 6 sn"
        } else {
            "Son 60 ölçüm    /    CPU ve RAM 1 sn    /    GPU 2 sn"
        };
        let inset = if narrow { 10. } else { 0. };
        let caption_rect = if narrow {
            [l, t + 48., r - 154., t + 80.]
        } else {
            [l, t + 44., r, t + 72.]
        };
        ui.canvas.label(
            caption_rect,
            caption,
            if narrow { 13. } else { 14. },
            false,
            style.muted,
        );
        let height = (b - t - 98. - inset) / 3.;
        let dark = ui.input.dark;
        let green = if dark {
            [0.34, 0.86, 0.72, 1.]
        } else {
            [0.03, 0.47, 0.37, 1.]
        };
        let temp = |v: Option<f64>| {
            v.filter(|n| (-20.0..=150.).contains(n))
                .map(|n| format!("{n:.0} °C"))
                .unwrap_or_else(|| "Sıcaklık yok".into())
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
            let top = t + 78. + inset + idx as f32 * (height + 10.);
            self.series[idx].draw(ui, [l, top, r, top + height], name, &detail, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_sensor_replies_cannot_cross_the_reset_boundary() {
        let old = Instant::now();
        let new = old + std::time::Duration::from_millis(1);
        assert!(!current_request(None, old));
        assert!(!current_request(Some(new), old));
        assert!(current_request(Some(new), new));
    }
    #[test]
    fn resetting_discards_samples_and_deadlines_without_changing_preferences() {
        for paused in [true, false] {
            let mut m = Monitor {
                paused,
                low_power: true,
                due: 21.,
                sensors_due: 24.,
                since: Some(Instant::now()),
                ..Default::default()
            };
            m.metrics.memory = "8 / 16 GiB".into();
            for series in &mut m.series {
                series.push(None);
                series.push(Some(0.));
            }
            m.update_sensors(
                18.,
                Some(SensorSample {
                    age: 1.,
                    load: Some(45.),
                    temperatures: [Some(42.), None],
                }),
            );
            m.reset_history();
            m.update_sensors(40., None);
            assert_eq!(m.paused, paused);
            assert!(m.low_power && m.metrics.memory.is_empty());
            assert!(m.since.is_none() && m.sensor_expiry.is_none());
            assert_eq!((m.due, m.sensors_due), (0., 0.));
            assert_eq!(m.temperatures, [None; 2]);
            assert!(
                m.series
                    .iter()
                    .all(|s| s.samples.is_empty() && s.summary.is_empty())
            );
        }
    }
    #[test]
    fn readings_expire_from_request_and_do_not_create_repeated_gaps() {
        let mut m = Monitor::default();
        let reading = |age| {
            Some(SensorSample {
                age,
                load: Some(0.),
                temperatures: [Some(45.), None],
            })
        };
        m.update_sensors(10., reading(3.));
        assert_eq!(m.sensor_expiry, Some(11.));
        assert_eq!(m.series[2].samples.back(), Some(&Some(0.)));
        m.update_sensors(11., reading(4.));
        assert_eq!(m.temperatures, [None; 2]);
        assert_eq!(m.series[2].samples.back(), Some(&None));
        m.update_sensors(12., None);
        assert_eq!(m.series[2].samples.len(), 2);
    }
    #[test]
    fn power_toggle_preserves_baseline_without_prolonging_old_samples() {
        let mut m = Monitor {
            due: 13.,
            sensors_due: 16.,
            sensor_expiry: Some(22.),
            since: Some(Instant::now()),
            ..Default::default()
        };
        m.reschedule(10.);
        assert_eq!(
            (m.due, m.sensors_due, m.sensor_expiry),
            (11., 12., Some(14.))
        );
        m.low_power = true;
        m.reschedule(10.);
        assert_eq!(m.sensor_expiry, Some(14.));
        assert!(m.since.is_some());
    }
    #[test]
    fn low_power_keeps_readings_between_slower_ticks() {
        let mut m = Monitor {
            low_power: true,
            ..Default::default()
        };
        assert_eq!(m.interval(), 3.);
        m.update_sensors(
            3.,
            Some(SensorSample {
                age: 3.,
                load: Some(1.),
                temperatures: [None, Some(43.)],
            }),
        );
        m.update_sensors(9., None);
        assert_eq!(m.temperatures[1], Some(43.));
        m.update_sensors(12., None);
        assert_eq!(m.temperatures[1], None);
    }
    #[test]
    fn history_keeps_zero_and_gaps_and_stays_bounded() {
        let mut h = History::default();
        for _ in 0..100 {
            h.push(Some(5.));
        }
        h.push(Some(0.));
        h.push(Some(f64::NAN));
        h.push(None);
        assert_eq!(h.samples.len(), LIMIT);
        assert_eq!(h.samples[LIMIT - 3], Some(0.));
        assert_eq!(h.samples[LIMIT - 2], None);
        assert_eq!(h.samples.back(), Some(&None));
    }
    #[test]
    fn statistics_follow_visible_valid_readings_and_keep_zero() {
        let mut h = History::default();
        for sample in [None, Some(-1.), Some(f64::NAN), Some(101.)] {
            h.push(sample);
        }
        assert!(h.summary.is_empty());
        for sample in [Some(0.), None, Some(75.), Some(100.)] {
            h.push(sample);
        }
        assert_eq!(
            h.summary,
            "Min %0,0    Ort %58,3    Maks %100,0    ·    3 ölçüm"
        );
        for _ in 0..LIMIT - 1 {
            h.push(None);
        }
        assert_eq!(
            h.summary,
            "Min %100,0    Ort %100,0    Maks %100,0    ·    1 ölçüm"
        );
        h.push(None);
        assert!(h.summary.is_empty());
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
        assert_eq!(m.series[0].samples.back(), Some(&Some(42.)));
        assert!(m.series[0].summary.contains("Ort %42,0"));
    }
}
