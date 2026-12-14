use super::{intel, local, sample, traffic, write_json};
use crate::wmi::{self, CIMV2, Session};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs};
type Result<T = ()> = std::result::Result<T, String>;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Baseline {
    time: String,
    cpu: f64,
    range: f64,
    ram: f64,
    total: f64,
    free: f64,
}
impl Baseline {
    fn new(samples: [(f64, f64, f64); 3], free: f64) -> Result<Self> {
        let total = samples[0].2;
        if samples.iter().any(|s| s.2 != total) {
            return Err("Bellek kapasitesi ölçüm sırasında değişti.".into());
        }
        let mut values = samples.map(|s| s.0);
        values.sort_by(f64::total_cmp);
        Ok(Self {
            time: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            cpu: values.iter().sum::<f64>() / 3.,
            range: values[2] - values[0],
            ram: samples.iter().map(|s| s.1).sum::<f64>() / 3.,
            total,
            free,
        })
    }
    fn compare(&self, prev: &Self) -> String {
        if prev.total != self.total {
            return "Bellek kapasitesi değişti. Yeni referans oluşturun.".into();
        }
        let delta = self.cpu - prev.cpu;
        let note = if delta.abs() <= self.range.max(prev.range).max(1.) {
            "CPU farkı küçük veya örnekler değişken."
        } else {
            "Aynı yükle tekrarlayarak doğrulayın."
        };
        format!(
            "Son iki ölçüm • CPU {delta:+.1} puan • RAM {:+.2} GiB • Boş alan {:+.1} GiB\n{note}",
            self.ram - prev.ram,
            self.free - prev.free
        )
    }
}

fn disk_space() -> Result<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let system = std::env::var_os("SystemRoot").ok_or("Windows dizini bulunamadı.")?;
    let path: Vec<u16> = system.encode_wide().chain(Some(0)).collect();
    let (mut available, mut capacity) = (0, 0);
    // SAFETY: path is NUL terminated and both outputs live through the call.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            &mut capacity,
            std::ptr::null_mut(),
        )
    } == 0
        || capacity == 0
    {
        return Err("Sistem diski okunamadı.".into());
    }
    Ok((available, capacity))
}
fn history(record: bool) -> Result {
    let path = local()?.join("measurements.json");
    let new = if record {
        let samples = [sample(5)?, sample(5)?, sample(5)?];
        let free = disk_space()?.0 as f64 / 1073741824.;
        Some(Baseline::new(samples, free)?)
    } else {
        None
    };
    let mut rows: Vec<Baseline> = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes))
            .map_err(|e| format!("Geçmiş okunamadı. Dosya korunuyor • {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    if let Some(item) = new {
        rows.insert(0, item);
        rows.truncate(20);
        write_json(&path, &rows)?
    }
    if rows.len() > 1 {
        println!("{}", rows[0].compare(&rows[1]))
    }
    if rows.is_empty() {
        println!("Henüz ölçüm yok.")
    }
    for r in rows {
        println!(
            "{} • CPU %{:.1} • Aralık {:.1} puan • RAM {:.2}/{:.2} GiB • {:.1} GiB boş",
            r.time, r.cpu, r.range, r.ram, r.total, r.free
        )
    }
    Ok(())
}

fn thermal_zones() -> Result {
    println!(
        "ACPI bölgeleri çekirdek sıcaklığını göstermez. Performans sınırı tek başına ısıl kısıtlama kanıtı değildir."
    );
    let session = Session::open(CIMV2)?;
    for i in 0..10 {
        println!("{}", chrono::Local::now().format("%H:%M:%S"));
        match session.rows(
            "Win32_PerfFormattedData_Counters_ProcessorInformation",
            &["ProcessorFrequency", "PercentPerformanceLimit"],
            "WHERE Name='_Total'",
        ) {
            Ok(rows) => {
                for r in rows {
                    println!(
                        "CPU • {} MHz • Performans sınırı %{}",
                        r["ProcessorFrequency"], r["PercentPerformanceLimit"]
                    );
                }
            }
            Err(e) => println!("{e}"),
        }
        match session.rows(
            "Win32_PerfFormattedData_Counters_ThermalZoneInformation",
            &["Name", "HighPrecisionTemperature", "PercentPassiveLimit"],
            "",
        ) {
            Ok(rows) => {
                for r in rows {
                    let temp = r["HighPrecisionTemperature"]
                        .as_f64()
                        .map(|t| t / 10. - 273.15)
                        .filter(|t| *t > -50. && *t < 180.)
                        .map_or_else(|| "—".into(), |t| format!("{t:.1} °C"));
                    println!(
                        "{} • {temp} • Pasif sınır %{}",
                        r["Name"].as_str().unwrap_or("ACPI"),
                        r["PercentPassiveLimit"]
                    );
                }
            }
            Err(e) => println!("{e}"),
        }
        if i < 9 {
            std::thread::sleep(std::time::Duration::from_secs(1))
        }
    }
    Ok(())
}
fn thermal() -> Result {
    let task = std::thread::spawn(|| {
        let mut total = 0;
        let mut count = 0;
        for i in 0..10 {
            let Some(row) = intel::read(true) else { break };
            total += 1;
            if row.contains("ısıl sınır") {
                count += 1
            }
            println!("{} • {row}", chrono::Local::now().format("%H:%M:%S"));
            if i < 9 {
                std::thread::sleep(std::time::Duration::from_secs(1))
            }
        }
        if total > 0 {
            println!("Intel GPU ısıl sınırı • {count}/{total} örnekte etkin")
        }
    });
    let result = thermal_zones();
    task.join().map_err(|_| "Intel ölçümü durdu.")?;
    result
}

struct Snapshot {
    memory: f64,
    total: f64,
    cores: u32,
    elapsed: f64,
    first: Vec<Process>,
    last: Vec<Process>,
}
struct Process {
    key: String,
    name: String,
    cpu: f64,
    private: f64,
    working: f64,
}
#[derive(Default)]
struct Load {
    cpu: f64,
    private: f64,
    delta: f64,
    working: f64,
}
fn process(row: &Value) -> Option<Process> {
    let pid = row["ProcessId"].as_u64().filter(|p| *p != 0)?;
    let started = row["CreationDate"].as_str().filter(|v| !v.is_empty())?;
    let name = row["Name"].as_str()?;
    Some(Process {
        key: format!("{pid}-{started}"),
        name: name.strip_suffix(".exe").unwrap_or(name).to_owned(),
        cpu: row["KernelModeTime"]
            .as_u64()?
            .checked_add(row["UserModeTime"].as_u64()?)? as f64
            / 10_000_000.,
        private: row["PrivatePageCount"].as_u64()? as f64 / 1048576.,
        working: row["WorkingSetSize"].as_u64()? as f64 / 1048576.,
    })
}
fn processes(session: &Session) -> Result<Vec<Process>> {
    let list = session.rows(
        "Win32_Process",
        &[
            "ProcessId",
            "CreationDate",
            "Name",
            "KernelModeTime",
            "UserModeTime",
            "PrivatePageCount",
            "WorkingSetSize",
        ],
        "",
    )?;
    let result: Vec<_> = list.iter().filter_map(process).collect();
    if result.is_empty() {
        return Err("Süreç sayaçları alınamadı.".into());
    }
    Ok(result)
}
fn ram() -> Result<(f64, f64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: struct length is initialized for this Windows target.
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0
        || mem.ullTotalPhys == 0
        || mem.ullAvailPhys > mem.ullTotalPhys
    {
        return Err("Bellek okunamadı.".into());
    }
    Ok((
        (mem.ullTotalPhys - mem.ullAvailPhys) as f64 / 1073741824.,
        mem.ullTotalPhys as f64 / 1073741824.,
    ))
}
fn resources(seconds: u32) -> Result {
    let session = Session::open(CIMV2)?;
    let (memory, total) = ram()?;
    let cores = std::thread::available_parallelism()
        .map_err(|e| e.to_string())?
        .get() as u32;
    let first = processes(&session)?;
    let started = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_secs(seconds.into()));
    let last = processes(&session)?;
    let snap = Snapshot {
        memory,
        total,
        cores,
        elapsed: started.elapsed().as_secs_f64(),
        first,
        last,
    };
    if snap.cores == 0 || snap.elapsed <= 0. {
        return Err("İşlemci sayacı okunamadı.".into());
    }
    let first: BTreeMap<_, _> = snap
        .first
        .into_iter()
        .map(|r| (r.key, (r.cpu, r.private)))
        .collect();
    let mut groups = BTreeMap::<String, Load>::new();
    for p in snap.last {
        if let Some(&(cpu, private)) = first.get(&p.key) {
            let item = groups.entry(p.name).or_default();
            item.cpu += (p.cpu - cpu).max(0.) * 100. / snap.elapsed / snap.cores as f64;
            item.private += p.private;
            item.delta += p.private - private;
            item.working += p.working;
        }
    }
    let mut ranks = groups.into_iter().collect::<Vec<_>>();
    ranks.sort_by(|a, b| b.1.cpu.total_cmp(&a.1.cpu));
    println!(
        "Başlangıç RAM {:.2}/{:.2} GiB • {:.1} saniye • Her iki örnekte görülen süreçler",
        snap.memory, snap.total, snap.elapsed
    );
    for (n, p) in ranks.iter().take(10) {
        println!(
            "{n} • CPU %{:.1} • Çalışma kümesi {:.0} MiB",
            p.cpu, p.working
        )
    }
    ranks.sort_by(|a, b| b.1.private.total_cmp(&a.1.private));
    for (n, p) in ranks.iter().take(10) {
        println!(
            "{n} • Özel bellek {:.0} MiB • {:+.1} MiB",
            p.private, p.delta
        )
    }
    if seconds > 1 {
        println!("Son RAM {:.2} GiB", ram()?.0);
        for r in session.rows(
            "Win32_PageFileUsage",
            &["Name", "CurrentUsage", "AllocatedBaseSize"],
            "",
        )? {
            println!(
                "{} • {} / {} MiB",
                r["Name"].as_str().unwrap_or("Sanal bellek"),
                r["CurrentUsage"],
                r["AllocatedBaseSize"]
            );
        }
        for r in session.rows(
            "Win32_PerfFormattedData_PerfOS_Processor",
            &["Name", "PercentProcessorTime"],
            "",
        )? {
            println!(
                "CPU {} • %{}",
                r["Name"].as_str().unwrap_or("—"),
                r["PercentProcessorTime"]
            );
        }
    }
    Ok(())
}

pub(super) fn analysis(args: &[&str]) -> Result {
    let profile = match args {
        [] | ["auto"] => None,
        ["oyun" | "gelistirici" | "gizlilik"] => Some(args[0]),
        _ => return Err("analysis [auto | oyun | gelistirici | gizlilik]".into()),
    };
    let (_, used, total) = sample(1)?;
    let (avail, capacity) = disk_space()?;
    let free = avail as f64 * 100. / capacity as f64;
    let gpu = wmi::query("Win32_VideoController", &["Name"])?
        .iter()
        .filter_map(|row| row["Name"].as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let startup = wmi::query("Win32_StartupCommand", &["Name"])?.len();
    let battery = wmi::query("Win32_Battery", &["Name"]).is_ok_and(|rows| !rows.is_empty());
    println!(
        "RAM {used:.1}/{total:.1} GiB • Sistem diski %{free:.1} boş • {gpu}\nBaşlangıç kayıtları • {startup}"
    );
    if gpu.contains("Arc") {
        println!(
            "{}",
            intel::read(false).unwrap_or_else(|| "Intel Resizable BAR bilgisi okunamadı.".into())
        )
    }
    if free < 10. {
        println!("Boş alan düşük. Disk analizinden büyük klasörleri inceleyin.")
    }
    if used / total >= 0.85 {
        println!("Bellek kullanımı yüksek. Süreçleri yük altında tekrar ölçün.")
    }
    let name = profile.unwrap_or(if total <= 8. || used / total >= 0.85 {
        "dusuk"
    } else if battery {
        "dizustu"
    } else {
        "dengeli"
    });
    resources(1)?;
    println!("Önerilen profil • {name}");
    crate::profiles::run(&["preview".into(), name.into()])
}
pub(super) fn run(args: &[&str]) -> Result {
    match args{
 ["baseline"]=>history(true),["history"]=>history(false),
 ["game-check"]=>crate::games::play::check(),["game-load"]=>crate::games::play::load(),
 ["cpu30"]=>resources(30),["cpu60"]=>resources(60),
 ["boot"]=>crate::events::boot(),["disk"]=>crate::inventory::disk(),
 ["power"]|["power","--json"]=>crate::inventory::power(args.len()==2),["thermal"]=>thermal(),
 ["ipv4"|"ipv6"|"idle"|"download"|"upload"]=>traffic::latency(args[0]),
 _=>Err("lab baseline | history | game-load | game-check | cpu30 | cpu60 | boot | disk | power | thermal | ipv4 | ipv6 | idle | download | upload".into())
 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_format() {
        let item = Baseline::new([(10., 3., 16.), (13., 4., 16.), (7., 5., 16.)], 123.).unwrap();
        assert_eq!(item.range, 6.);
        assert_eq!(item.cpu, 10.);
        assert_eq!(item.ram, 4.);
        let data = serde_json::to_value(&item).unwrap();
        for key in ["Time", "Cpu", "Range", "Ram", "Total", "Free"] {
            assert!(data.get(key).is_some())
        }
        assert!(item.compare(&item).contains("küçük"));
        assert!(Baseline::new([(10., 3., 16.), (13., 4., 8.), (7., 5., 16.)], 123.).is_err());
    }
    #[test]
    fn process_identity_includes_creation_time() {
        let mut row = serde_json::json!({"ProcessId":15,"Name":"app.exe","CreationDate":"first","KernelModeTime":5500000,"UserModeTime":4500000,"WorkingSetSize":0,"PrivatePageCount":0});
        let first = process(&row).unwrap();
        assert_eq!(first.cpu, 1.);
        row["CreationDate"] = "second".into();
        assert_ne!(first.key, process(&row).unwrap().key);
        row["CreationDate"] = Value::Null;
        assert!(process(&row).is_none());
    }
}
