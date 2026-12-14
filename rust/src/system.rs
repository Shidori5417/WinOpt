use std::time::Duration;
#[path = "care.rs"]
mod care;
#[path = "intel.rs"]
pub(crate) mod intel;
#[path = "lab.rs"]
mod lab;
pub(crate) use lab::disk_space;
#[path = "traffic.rs"]
mod traffic;
fn local() -> Result<std::path::PathBuf, String> {
    Ok(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA eksik.")?)
            .join("WinOpt"),
    )
}
fn write_json(path: &std::path::Path, value: &impl serde::Serialize) -> Result<(), String> {
    use std::{fs, io::Write};
    let tmp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir_all(path.parent().ok_or("Hedef klasör eksik.")?).map_err(|e| e.to_string())?;
    let data = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
}
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

fn times() -> Result<(u64, u64), String> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // GetSystemTimes includes idle ticks in kernel time.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Ok((ticks(idle), ticks(kernel) + ticks(user)))
}
fn usage(start: (u64, u64), end: (u64, u64)) -> Option<f64> {
    let idle = end.0.checked_sub(start.0)?;
    let total = end.1.checked_sub(start.1)?;
    if total == 0 {
        return None;
    }
    Some(100. * total.checked_sub(idle)? as f64 / total as f64)
}
pub(crate) fn sample(seconds: u32) -> Result<(f64, f64, f64), String> {
    if seconds == 0 {
        return Err("Ölçüm süresi sıfır olamaz.".into());
    }
    let start = times()?;
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut used = 0.;
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0
            || mem.ullTotalPhys == 0
            || mem.ullAvailPhys > mem.ullTotalPhys
        {
            return Err("Bellek ölçülemedi.".into());
        }
        used += (mem.ullTotalPhys - mem.ullAvailPhys) as f64;
    }
    let cpu = usage(start, times()?).ok_or("İşlemci sayaçları tutarsız.")?;
    let gib = 1073741824.;
    Ok((
        cpu,
        used / seconds as f64 / gib,
        mem.ullTotalPhys as f64 / gib,
    ))
}
#[path = "services.rs"]
pub(crate) mod services;
fn measure(seconds: u32) -> Result<(), String> {
    let (cpu, used, total) = sample(seconds)?;
    println!(
        "{}   CPU %{cpu:.1}   RAM {:.2} / {:.2} GiB",
        chrono::Local::now().format("%H:%M:%S"),
        used,
        total
    );
    Ok(())
}

pub fn run(cmd: &str, args: &[String]) -> Result<(), String> {
    if cmd == "hardware" && args == ["--json"] {
        return crate::inventory::hardware(true);
    }
    if cmd == "measure" && args == ["--json"] {
        let values = sample(5)?;
        println!(
            "{}",
            serde_json::to_string(&values).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    let argv = args.iter().map(String::as_str).collect::<Vec<_>>();
    if cmd == "security" && argv == ["--json"] {
        return crate::inventory::security(true);
    }
    if cmd == "battery" && argv == ["--json"] {
        return crate::inventory::battery(true);
    }
    match cmd {
        "lab" => return lab::run(&argv),
        "analysis" => return lab::analysis(&argv),
        "traffic" => return traffic::run(&argv),
        "maintenance" | "drivers" | "health" | "recovery" => return care::run(cmd, &argv),
        _ => (),
    }
    let mut only = Vec::new();
    let mut details = false;
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        match a.as_str() {
            "--only" if matches!(cmd, "services" | "startup") => only.extend(
                iter.next()
                    .ok_or("--only değer bekliyor")?
                    .split(',')
                    .map(str::trim),
            ),
            "--details" if matches!(cmd, "services" | "startup") => details = true,
            _ => return Err(format!("Bilinmeyen seçenek: {a}")),
        }
    }
    match cmd {
        "measure" => measure(5),
        "monitor" => {
            let load = crate::sensors::start_load();
            measure(1)?;
            crate::sensors::report(load)
        }
        "hardware" => {
            crate::inventory::hardware(false)?;
            if let Some(report) = intel::read(false) {
                println!("{report}")
            }
            Ok(())
        }
        "startup" => crate::startup::applications(&only, details, false),
        "services" => services::list(&only, details),
        "battery" => crate::inventory::battery(false),
        "security" => crate::inventory::security(false),
        "updates" => crate::inventory::updates(),
        _ => Err("Bilinmeyen komut".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_usage() {
        assert_eq!(usage((10, 20), (30, 100)), Some(75.));
        assert_eq!(usage((0, 0), (0, 0)), None);
        assert_eq!(usage((5, 20), (2, 30)), None);
        assert_eq!(usage((0, 0), (20, 10)), None);
    }
}
