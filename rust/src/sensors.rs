//! Highest valid CPU/GPU readings and busiest graphics engine.
#[path = "cpu.rs"]
mod cpu;
use crate::engine::powershell;
use serde_json::{Value, json};
use std::collections::HashMap;
use windows_sys::Win32::{
    Foundation::FreeLibrary,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

// D3DKMT declarations from d3dkmthk.h. LUID is two 32-bit fields, not a u64.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Adapter {
    handle: u32,
    luid: [u32; 2],
    sources: u32,
    precise_regions: u32,
}
#[repr(C)]
struct Enumeration {
    count: u32,
    adapters: *mut Adapter,
}
#[repr(C)]
struct Query {
    handle: u32,
    kind: u32,
    data: *mut Performance,
    size: u32,
}
#[repr(C)]
#[derive(Default)]
struct Performance {
    physical_adapter: u32,
    frequency: u64,
    max_frequency: u64,
    max_overclock: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: u32,
    power_override: u8,
}

fn celsius(tenths: u32) -> Option<f64> {
    (1..=1500).contains(&tenths).then_some(tenths as f64 / 10.0)
}

fn driver_temperature() -> Option<f64> {
    type Enumerate = unsafe extern "system" fn(*mut Enumeration) -> i32;
    type Read = unsafe extern "system" fn(*mut Query) -> i32;
    type Close = unsafe extern "system" fn(*const u32) -> i32;
    if !cfg!(target_pointer_width = "64") {
        return None;
    }
    // SAFETY: resolve all three entry points before opening any handle. The
    // buffers outlive the synchronous calls and each opened handle is closed
    // before releasing the library, including adapters with no telemetry.
    unsafe {
        let dll = LoadLibraryExW(
            windows_sys::w!("gdi32.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return None;
        }
        let read = || {
            let enumerate: Enumerate =
                std::mem::transmute(GetProcAddress(dll, c"D3DKMTEnumAdapters2".as_ptr().cast())?);
            let query: Read = std::mem::transmute(GetProcAddress(
                dll,
                c"D3DKMTQueryAdapterInfo".as_ptr().cast(),
            )?);
            let close: Close =
                std::mem::transmute(GetProcAddress(dll, c"D3DKMTCloseAdapter".as_ptr().cast())?);
            let mut adapters = [Adapter::default(); 16];
            let mut list = Enumeration {
                count: adapters.len() as u32,
                adapters: adapters.as_mut_ptr(),
            };
            if enumerate(&mut list) != 0 {
                return None;
            }
            let mut highest = None;
            for adapter in adapters.iter().take(list.count as usize) {
                let mut perf = Performance::default();
                let mut request = Query {
                    handle: adapter.handle,
                    kind: 62,
                    data: &mut perf,
                    size: size_of::<Performance>() as u32,
                };
                let status = query(&mut request);
                close(&adapter.handle);
                if status == 0
                    && let Some(t) = celsius(perf.temperature)
                {
                    highest = Some(f64::max(highest.unwrap_or(t), t));
                }
            }
            highest
        };
        let result = read();
        FreeLibrary(dll);
        result
    }
}

const QUERY: &str = r#"
$engines=@()
try{
    $engines=@(Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -Property Name,UtilizationPercentage -OperationTimeoutSec 4 |
        Select-Object Name,UtilizationPercentage)
}catch{}
$sensors=foreach($scope in 'root/LibreHardwareMonitor','root/OpenHardwareMonitor'){
    try{
        Get-CimInstance -Namespace $scope -ClassName Sensor -Filter "SensorType='Temperature'" -Property Name,Identifier,Value -OperationTimeoutSec 4 |
            Select-Object Name,Identifier,Value
    }catch{}
}
@{engines=$engines;sensors=@($sensors)}
"#;

fn busiest(data: &Value) -> Option<f64> {
    let mut map = HashMap::new();
    for item in data.as_array()? {
        let Some(name) = item["Name"].as_str() else {
            continue;
        };
        let name = name.to_ascii_lowercase();
        let Some(index) = name.find("luid_") else {
            continue;
        };
        let Some(load) = item["UtilizationPercentage"]
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.)
        else {
            continue;
        };
        *map.entry(name[index..].to_owned()).or_insert(0.) += load;
    }
    map.into_values().reduce(f64::max).map(|v| v.min(100.))
}

fn temperature(data: &Value, device: &str) -> Option<f64> {
    data.as_array()?
        .iter()
        .filter_map(|sensor| {
            let name = sensor["Name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if name.contains("distance to tjmax")
                || !sensor["Identifier"]
                    .as_str()?
                    .to_ascii_lowercase()
                    .contains(device)
            {
                return None;
            }
            sensor["Value"]
                .as_f64()
                .filter(|t| (-20.0..=150.0).contains(t))
        })
        .reduce(f64::max)
}

pub fn report() -> Result<(), String> {
    let data = powershell(QUERY, &json!({}))?;
    let usage = busiest(&data["engines"]);
    let cpu_wmi = temperature(&data["sensors"], "cpu");
    let cpu = cpu_wmi.or_else(cpu::temperature);
    let gpu = temperature(&data["sensors"], "gpu").or_else(driver_temperature);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_layout_and_limits() {
        assert_eq!(size_of::<Adapter>(), 20);
        assert_eq!(std::mem::offset_of!(Performance, temperature), 56);
        assert_eq!(size_of::<Performance>(), 64);
        assert_eq!(celsius(0), None);
        assert_eq!(celsius(471), Some(47.1));
        assert_eq!(celsius(1501), None);
    }
    #[test]
    fn uses_engine_peak_instead_of_total_load() {
        let rows = json!([
            {"Name":"pid_1_luid_1","UtilizationPercentage":39},
            {"Name":"pid_2_LUID_1","UtilizationPercentage":44},
            {"Name":"pid_1_luid_2","UtilizationPercentage":61},
            {"Name":"other","UtilizationPercentage":99}
        ]);
        assert_eq!(busiest(&rows), Some(83.));
    }
    #[test]
    fn ignores_temperature_margin_and_invalid_values() {
        let rows = json!([
            {"Identifier":"/intelcpu/0","Name":"Core #2 Distance to TjMax","Value":95},
            {"Identifier":"/intelcpu/0","Name":"Core #1","Value":49.2},
            {"Identifier":"/intelcpu/0","Name":"Core #3","Value":158},
            {"Identifier":"/GPU/0","Value":52}
        ]);
        assert_eq!(temperature(&rows, "cpu"), Some(49.2));
        assert_eq!(temperature(&rows, "gpu"), Some(52.));
    }
}
