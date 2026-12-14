use crate::gpu_counter::Counter;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

// Throttle denied driver opens only. Never reuse a temperature sample.
#[derive(Default)]
struct PackageProbe {
    denied_at: Option<Instant>,
}
impl PackageProbe {
    fn sample(
        &mut self,
        now: Instant,
        read: impl FnOnce() -> Result<f64, &'static str>,
    ) -> Result<f64, &'static str> {
        if self
            .denied_at
            .is_some_and(|last| now.duration_since(last) < Duration::from_secs(30))
        {
            return Err(crate::cpu::ACCESS_DENIED);
        }
        let result = read();
        self.denied_at = (result == Err(crate::cpu::ACCESS_DENIED)).then_some(now);
        result
    }
}
pub struct Reading {
    pub requested: std::time::Instant,
    pub usage: Option<f64>,
    pub cpu: Result<f64, &'static str>,
    pub gpu: Option<f64>,
}
pub struct Worker {
    send: SyncSender<std::time::Instant>,
    rx: Receiver<Reading>,
}
impl Worker {
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        let (send, requests) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        // A slow performance provider must not block the temperature sensors.
        // A per-request reply channel prevents a late result reaching a new tick.
        let (query, ticks) = mpsc::sync_channel::<SyncSender<Option<f64>>>(0);
        std::thread::spawn(move || {
            let mut counter = Counter::open();
            while let Ok(reply) = ticks.recv() {
                let _ = reply.send(counter.as_mut().and_then(Counter::read));
            }
        });
        std::thread::spawn(move || {
            let mut package = PackageProbe::default();
            while let Ok(requested) = requests.recv() {
                let (reply, load) = mpsc::sync_channel(1);
                let _ = query.try_send(reply);
                let cpu = package.sample(Instant::now(), crate::cpu::temperature);
                let gpu = crate::thermals::driver_temperature();
                let usage = load
                    .recv_timeout(std::time::Duration::from_millis(150))
                    .ok()
                    .flatten();
                let data = Reading {
                    requested,
                    usage,
                    cpu,
                    gpu,
                };
                if results.send(data).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { send, rx }
    }
    pub fn request(&self) {
        let _ = self.send.try_send(std::time::Instant::now());
    }
    pub fn read(&self) -> Option<Reading> {
        self.rx.try_recv().ok()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_permission_failures_delay_retries() {
        let mut probe = PackageProbe::default();
        let start = Instant::now();
        let denied = Err(crate::cpu::ACCESS_DENIED);
        assert_eq!(probe.sample(start, || denied), denied);
        assert_eq!(
            probe.sample(start + Duration::from_secs(29), || panic!()),
            denied
        );
        let retry = start + Duration::from_secs(30);
        assert_eq!(probe.sample(retry, || Ok(47.)), Ok(47.));
        assert_eq!(
            probe.sample(retry, || Err("unavailable")),
            Err("unavailable")
        );
        assert_eq!(probe.sample(retry, || Ok(49.)), Ok(49.));
    }
    #[test]
    #[ignore = "hardware smoke test"]
    fn pdh() {
        let mut c = Counter::open().expect("GPU counter");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let v = c.read().expect("GPU sample");
        println!("GPU {v}%");
        assert!((0.0..=100.0).contains(&v));
    }
}
