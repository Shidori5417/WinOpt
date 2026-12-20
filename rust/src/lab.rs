use super::{intel, local, sample, traffic, write_json};
use crate::baseline::Baseline;
use crate::wmi::{self, CIMV2, Session};
use serde_json::Value;
use std::{collections::BTreeMap, fs};
type Result<T = ()> = std::result::Result<T, String>;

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
}
pub(crate) fn disk_space() -> Result<(u64, u64)> {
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
fn history(record: bool, json: bool) -> Result {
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
    if json {
        println!(
            "{}",
            serde_json::to_string(&rows).map_err(|e| e.to_string())?
        );
        return Ok(());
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
    resource_report(seconds, false).map(|_| ())
}
fn resource_report(seconds: u32, quick: bool) -> Result<String> {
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
    if quick {
        let (cpu, load) = ranks.first().ok_or("Süreç bilgileri alınamadı.")?;
        let (ram, usage) = ranks
            .iter()
            .max_by(|a, b| a.1.private.total_cmp(&b.1.private))
            .ok_or("Süreç bilgileri alınamadı.")?;
        return Ok(format!(
            "En yüksek CPU  ·  {cpu} %{:.1}     Özel bellek  ·  {ram} {:.0} MiB",
            load.cpu, usage.private
        ));
    }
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
    Ok(String::new())
}
fn decide(
    purpose: Option<&str>,
    used: f64,
    total: f64,
    confirm: impl FnOnce() -> Option<(f64, f64)>,
    battery: impl FnOnce() -> Option<bool>,
) -> (&str, String) {
    if let Some(key) = purpose {
        return (key, "Kullanım amacını siz seçtiniz.".into());
    }
    if total <= 8. {
        return (
            "dusuk",
            format!("Kullanılabilir RAM kapasitesi {total:.1} GiB (eşik 8 GiB)."),
        );
    }
    let mut memory = "RAM kullanımı %85 altında.".to_string();
    if used / total >= 0.85 {
        match confirm() {
            Some((second, capacity)) if capacity == total && second / total >= 0.85 => {
                return (
                    "dusuk",
                    format!(
                        "İki ölçümde de RAM kullanımı yüksek (%{:.1} ve %{:.1}).",
                        used / total * 100.,
                        second / total * 100.
                    ),
                );
            }
            Some((_, capacity)) if capacity == total => {
                memory = "RAM kullanımı %85 altına indi.".into()
            }
            _ => memory = "RAM yükü doğrulanamadı.".into(),
        }
    }
    let power = battery();
    let note = match power {
        Some(true) => "Pil algılandı.",
        Some(false) => "Pil algılanmadı.",
        None => "Pil bilgisi okunamadı.",
    };
    (
        if power == Some(true) {
            "dizustu"
        } else {
            "dengeli"
        },
        format!("{memory} {note}"),
    )
}
#[cfg(test)]
fn recommendation(purpose: Option<&str>, used: f64, total: f64, battery: bool) -> &str {
    decide(
        purpose,
        used,
        total,
        || Some((used, total)),
        || Some(battery),
    )
    .0
}
#[test]
fn automatic_analysis_confirms_pressure_and_handles_missing_data() {
    assert_eq!(
        decide(Some("oyun"), 0., 0., || panic!(), || panic!()).0,
        "oyun"
    );
    assert_eq!(decide(None, 5., 8., || panic!(), || panic!()).0, "dusuk");
    assert_eq!(
        decide(None, 17., 20., || Some((18., 20.)), || panic!()).0,
        "dusuk"
    );
    assert_eq!(
        decide(None, 17., 20., || Some((16., 20.)), || Some(true)).0,
        "dizustu"
    );
    let (key, reason) = decide(None, 17., 20., || None, || None);
    assert_eq!(key, "dengeli");
    assert!(reason.contains("doğrulanamadı") && reason.contains("okunamadı"));
}
#[test]
fn purpose_precedes_memory_pressure_and_battery() {
    assert_eq!(recommendation(Some("oyun"), 7., 8., true), "oyun");
    assert_eq!(recommendation(None, 17., 20., true), "dusuk");
    assert_eq!(recommendation(None, 4., 8., false), "dusuk");
    assert_eq!(recommendation(None, 5., 16., true), "dizustu");
    assert_eq!(recommendation(None, 5., 16., false), "dengeli");
}
#[derive(Debug, PartialEq, Eq)]
enum AnalysisMode {
    Console,
    Full,
    Brief,
}
fn analysis_args<'a>(args: &[&'a str]) -> Result<(Option<&'a str>, AnalysisMode)> {
    let (args, mode) = match args {
        [rest @ .., "--brief", "--json"] => (rest, AnalysisMode::Brief),
        [rest @ .., "--json"] => (rest, AnalysisMode::Full),
        _ => (args, AnalysisMode::Console),
    };
    let profile = match args {
        [] | ["auto"] => None,
        ["oyun" | "gelistirici" | "gizlilik"] => Some(args[0]),
        _ => {
            return Err(
                "analysis [auto | oyun | gelistirici | gizlilik] [--json | --brief --json]".into(),
            );
        }
    };
    Ok((profile, mode))
}
fn emit_advice(
    profile: Option<&str>,
    name: &str,
    reason: String,
    sampled_at: String,
    summary: Vec<String>,
) -> Result {
    let mut report = crate::advice::Advice {
        purpose: profile.unwrap_or("auto").into(),
        reason,
        sampled_at,
        summary,
        ..Default::default()
    };
    crate::profiles::suggestions(name, &mut report)?;
    serde_json::to_writer(std::io::stdout().lock(), &report).map_err(|e| e.to_string())
}
fn has_battery() -> Option<bool> {
    wmi::query("Win32_Battery", &["Name"])
        .ok()
        .map(|rows| !rows.is_empty())
}
pub(super) fn analysis(args: &[&str]) -> Result {
    let (profile, mode) = analysis_args(args)?;
    let sampled_at = chrono::Local::now().format("%d.%m.%Y %H:%M:%S").to_string();
    let (used, total) = if mode == AnalysisMode::Brief && profile.is_some() {
        (0., 0.)
    } else {
        ram()?
    };
    let (name, reason) = decide(
        profile,
        used,
        total,
        || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            ram().ok()
        },
        has_battery,
    );
    if mode == AnalysisMode::Brief {
        return emit_advice(profile, name, reason, sampled_at, Vec::new());
    }
    let mut summary = vec![format!("RAM {used:.1} / {total:.1} GiB")];
    match disk_space() {
        Ok((available, capacity)) if capacity > 0 => {
            let free = available as f64 * 100. / capacity as f64;
            summary[0].push_str(&format!("  ·  Sistem diski %{free:.1} boş"));
            if free < 10. {
                summary.push("Boş alan düşük. Disk analizinden büyük klasörleri inceleyin.".into());
            }
        }
        _ => summary.push("Sistem diski okunamadı.".into()),
    }
    if used / total >= 0.85 {
        summary.push("Bellek kullanımı yüksek. Süreçleri yük altında tekrar ölçün.".into());
    }
    let gpu = wmi::query("Win32_VideoController", &["Name"])
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| row["Name"].as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .join(", ");
    let arc = gpu.to_ascii_lowercase().contains("arc");
    summary.push(if gpu.is_empty() {
        "Ekran kartı bilgisi alınamadı.".into()
    } else {
        gpu
    });
    if arc {
        summary.push(
            intel::read(false).unwrap_or_else(|| "Intel Resizable BAR bilgisi okunamadı.".into()),
        );
    }

    summary.push(
        crate::startup::enabled_summary()
            .unwrap_or_else(|_| "Başlangıç kayıtları okunamadı.".into()),
    );
    if mode == AnalysisMode::Full {
        summary.push(resource_report(1, true).unwrap_or_else(|_| "Süreç örneği alınamadı.".into()));
        return emit_advice(profile, name, reason, sampled_at, summary);
    }
    println!("{}", summary.join("\n"));
    resources(1)?;
    println!("Önerilen profil • {name}  ·  {sampled_at}\n{reason}");
    crate::profiles::run(&["preview".into(), name.into()])
}
pub(super) fn run(args: &[&str]) -> Result {
    match args{
 ["baseline"|"history"]|["baseline"|"history","--json"]=>history(args[0]=="baseline",args.len()==2),
 ["quality"]=>crate::network::quality(),
 ["game-check"]=>crate::games::play::check(),["game-load"]=>crate::games::play::load(),
 ["cpu30"]=>resources(30),["cpu60"]=>resources(60),
 ["boot"]=>crate::events::boot(),["disk"]=>crate::inventory::disk(),
 ["power"]|["power","--json"]=>crate::inventory::power(args.len()==2),["thermal"]=>thermal(),
 ["ipv4"|"ipv6"|"idle"|"download"|"upload"]=>traffic::latency(args[0]),
 _=>Err("lab baseline | history | game-load | game-check | cpu30 | cpu60 | boot | disk | power | thermal | quality | ipv4 | ipv6 | idle | download | upload".into())
 }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brief_analysis_requires_exact_json_suffix() {
        assert_eq!(analysis_args(&[]).unwrap(), (None, AnalysisMode::Console));
        assert_eq!(
            analysis_args(&["--brief", "--json"]).unwrap(),
            (None, AnalysisMode::Brief)
        );
        for key in ["auto", "oyun", "gelistirici", "gizlilik"] {
            let purpose = (key != "auto").then_some(key);
            assert_eq!(
                analysis_args(&[key, "--json"]).unwrap(),
                (purpose, AnalysisMode::Full)
            );
            assert_eq!(
                analysis_args(&[key, "--brief", "--json"]).unwrap(),
                (purpose, AnalysisMode::Brief)
            );
        }
        for bad in [
            &["--brief"][..],
            &["--json", "--brief"],
            &["--brief", "--brief", "--json"],
            &["bad", "--brief", "--json"],
        ] {
            assert!(analysis_args(bad).is_err());
        }
    }
    #[test]
    fn total_capacity_survives_json_and_legacy_rounding() {
        let total = 15.840137481689453;
        let row = Baseline::new([(25., 8., total); 3], 100.).unwrap();
        let mut old: Baseline = serde_json::from_slice(&serde_json::to_vec(&row).unwrap()).unwrap();
        assert_eq!(old.total, total);
        old.total = 15.840137481689451;
        assert!(row.compare(&old).contains("küçük"));
        old.total = total + 1. / 1073741824.;
        assert!(row.compare(&old).contains("kapasitesi"));
    }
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
