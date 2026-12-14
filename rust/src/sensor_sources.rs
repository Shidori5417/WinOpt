use crate::wmi;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::HashMap;

pub(crate) fn highest_cpu(native: Option<f64>, wmi: Option<f64>) -> Option<f64> {
    [native, wmi]
        .into_iter()
        .flatten()
        .filter(|v| (-20.0..=150.0).contains(v))
        .reduce(f64::max)
}
pub(crate) fn engines() -> Result<Value, String> {
    wmi::query(
        "Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine",
        &["Name", "UtilizationPercentage"],
    )
    .map(Value::Array)
}
pub(crate) fn temperatures() -> [Option<f64>; 2] {
    let mut sensors = Vec::new();
    for namespace in [r"ROOT\LibreHardwareMonitor", r"ROOT\OpenHardwareMonitor"] {
        if let Ok(mut rows) = wmi::Session::open(namespace).and_then(|session| {
            session.rows(
                "Sensor",
                &["Name", "Identifier", "Value"],
                "WHERE SensorType='Temperature'",
            )
        }) {
            sensors.append(&mut rows);
        }
    }
    let rows = Value::Array(sensors);
    [temperature(&rows, "cpu"), temperature(&rows, "gpu")]
}

pub(crate) fn busiest(data: &Value) -> Option<f64> {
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

pub(crate) fn usage() -> Option<f64> {
    engines().ok().and_then(|v| busiest(&v))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highest_valid_cpu_wins_regardless_of_provider() {
        for (a, b, result) in [
            (Some(42.), Some(63.), Some(63.)),
            (Some(55.), None, Some(55.)),
            (Some(f64::NAN), Some(-5.), Some(-5.)),
            (Some(160.), Some(-21.), None),
            (None, None, None),
        ] {
            assert_eq!(highest_cpu(a, b), result);
            assert_eq!(highest_cpu(b, a), result);
        }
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
