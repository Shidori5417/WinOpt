use crate::gpu_counter::Counter;
use std::sync::mpsc::{self, Receiver, SyncSender};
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
            while let Ok(requested) = requests.recv() {
                let (reply, load) = mpsc::sync_channel(1);
                let _ = query.try_send(reply);
                let cpu = crate::cpu::temperature();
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
    #[ignore = "hardware smoke test"]
    fn pdh() {
        let mut c = Counter::open().expect("GPU counter");
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let v = c.read().expect("GPU sample");
        println!("GPU {v}%");
        assert!((0.0..=100.0).contains(&v));
    }
}
