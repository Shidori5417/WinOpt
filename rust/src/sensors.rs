//! Highest valid CPU/GPU readings and busiest graphics engine.
#[path = "cpu.rs"]
mod cpu;
use crate::sensor_sources::{temperatures, usage};
use crate::thermals::driver_temperature;
use serde_json::json;
pub fn data() -> Result<(), String> {
    let [cpu, gpu] = temperatures();
    println!(
        "{}",
        json!({"gpu":usage(),"cpuTemp":cpu.or_else(cpu::temperature),"gpuTemp":gpu.or_else(driver_temperature)})
    );
    Ok(())
}
pub fn report() -> Result<(), String> {
    let [cpu_wmi, gpu_wmi] = temperatures();
    let cpu = cpu_wmi.or_else(cpu::temperature);
    let gpu = gpu_wmi.or_else(driver_temperature);
    let usage = usage();
    let display = |v: Option<f64>, unit: &str| {
        v.map_or_else(|| "Veri yok".into(), |n| format!("{n:.1} {unit}"))
    };
    println!("GPU yükü  {}", display(usage, "%"));
    println!(
        "Sıcaklık  •  CPU{}  {}  •  GPU  {}",
        if cpu.is_some() && cpu_wmi.is_none() {
            " paketi (PawnIO)"
        } else {
            ""
        },
        display(cpu, "°C"),
        display(gpu, "°C")
    );
    if cpu.is_none() {
        println!(
            "CPU sıcaklığı alınamadı. Intel Alder Lake masaüstü için PawnIO 2.2.0 ve yönetici izni gerekebilir. LibreHardwareMonitor ve OpenHardwareMonitor WMI sensörleri de desteklenir."
        );
    }
    Ok(())
}
