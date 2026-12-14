//! Highest valid CPU/GPU readings and busiest graphics engine.
#[path = "cpu.rs"]
mod cpu;
use crate::sensor_sources::{highest_cpu, temperatures, usage};
use crate::thermals::driver_temperature;
use serde_json::json;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

// A cold PDH query can take several seconds. Keep this wait off the CPU and
// temperature sampling path, with one shared deadline for the one-shot CLI.
pub struct Load {
    until: Instant,
    result: mpsc::Receiver<Option<f64>>,
}
impl Load {
    fn finish(self) -> Option<f64> {
        self.result
            .recv_timeout(self.until.saturating_duration_since(Instant::now()))
            .ok()
            .flatten()
    }
}
pub fn start_load() -> Load {
    let (tx, result) = mpsc::sync_channel(1);
    let until = Instant::now() + Duration::from_secs(3);
    std::thread::spawn(move || {
        let native = crate::gpu_counter::Counter::open().and_then(|mut counter| {
            if Instant::now() + Duration::from_secs(1) > until {
                return None;
            }
            std::thread::sleep(Duration::from_secs(1));
            counter.read()
        });
        let value = native.or_else(|| {
            if Instant::now() < until {
                usage()
            } else {
                None
            }
        });
        let _ = tx.send(value);
    });
    Load { until, result }
}
pub fn data() -> Result<(), String> {
    let load = start_load();
    let [cpu, gpu] = temperatures();
    let cpu = highest_cpu(cpu::temperature().ok(), cpu);
    let gpu = gpu.or_else(driver_temperature);
    println!(
        "{}",
        json!({"gpu":load.finish(),"cpuTemp":cpu,"gpuTemp":gpu})
    );
    Ok(())
}

pub fn report(load: Load) -> Result<(), String> {
    let [cpu_wmi, gpu_wmi] = temperatures();
    let result = cpu::temperature();
    let cpu = highest_cpu(result.ok(), cpu_wmi);
    let gpu = gpu_wmi.or_else(driver_temperature);
    let usage = load.finish();
    let display = |v: Option<f64>, unit: &str| {
        v.map_or_else(|| "Veri yok".into(), |n| format!("{n:.1} {unit}"))
    };
    println!("GPU yükü  {}", display(usage, "%"));
    println!(
        "Sıcaklık  •  CPU{}  {}  •  GPU  {}",
        if cpu.is_some() && cpu != cpu_wmi {
            " paketi (PawnIO)"
        } else {
            ""
        },
        display(cpu, "°C"),
        display(gpu, "°C")
    );
    if cpu.is_none()
        && let Err(reason) = result
    {
        println!(
            "CPU sıcaklığı alınamadı. {reason} LibreHardwareMonitor ve OpenHardwareMonitor WMI sensörleri de desteklenir."
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expired_gpu_wait_returns_missing_or_already_queued_value() {
        for expected in [None, Some(0.), Some(25.)] {
            let (tx, result) = mpsc::sync_channel(1);
            if expected.is_some() {
                tx.send(expected).unwrap();
            }
            let load = Load {
                until: Instant::now(),
                result,
            };
            assert_eq!(load.finish(), expected);
        }
    }
}
