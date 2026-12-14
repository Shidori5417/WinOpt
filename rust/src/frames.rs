//! PresentMon capture, CSV analysis and C#-compatible frame history.
use crate::games::play;
#[path = "reports.rs"]
mod reports;
use reports::*;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn parse(input: impl Read) -> Result<Metrics, String> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(input);
    let header = reader.headers().map_err(|e| e.to_string())?;
    let index = |name: &str| header.iter().position(|s| s.eq_ignore_ascii_case(name));
    let frame = index("MsBetweenPresents")
        .or_else(|| index("FrameTime"))
        .ok_or("MsBetweenPresents veya FrameTime sütunu bulunamadı.")?;
    let app = index("Application");
    let pid = index("ProcessID");
    let swap = index("SwapChainAddress");
    let width = header.len();

    let mut groups = HashMap::new();
    let mut samples: Vec<Vec<f64>> = Vec::new();
    let mut row = csv::StringRecord::new();
    let mut rows = 0;
    while reader.read_record(&mut row).map_err(|e| e.to_string())? {
        rows += 1;
        if rows > 2_000_000 {
            return Err("Kayıt iki milyon satırdan uzun.".into());
        }
        if row.len() < width {
            continue;
        }
        let Ok(ms) = row[frame].parse::<f64>() else {
            continue;
        };
        if !valid_interval(ms) {
            continue;
        }
        let key = (
            app.map_or(UNNAMED, |i| &row[i]).to_owned(),
            pid.map_or("", |i| &row[i]).to_owned(),
            swap.map_or("", |i| &row[i]).to_owned(),
        );
        let group = *groups.entry(key).or_insert_with(|| {
            samples.push(Vec::new());
            samples.len() - 1
        });
        if group >= 4096 {
            return Err("Çok fazla görüntü zinciri.".into());
        }
        samples[group].push(ms);
    }
    // Iteration order of a hash map is arbitrary. Resolve ties by first observation.
    let ((name, _, _), group) = groups
        .into_iter()
        .max_by_key(|(_, i)| (samples[*i].len(), std::cmp::Reverse(*i)))
        .ok_or("Geçerli kare aralığı bulunamadı.")?;
    let mut data = samples.swap_remove(group);
    let count = data.len();
    if count < 100 {
        return Err(
            "Aynı işlem ve görüntü zinciri için en az 100 geçerli kare aralığı gerekli.".into(),
        );
    }
    let mut peaks = vec![0.0_f64; BUCKETS];
    for (i, &v) in data.iter().enumerate() {
        let bucket = i * BUCKETS / count;
        peaks[bucket] = peaks[bucket].max(v);
    }
    data.sort_unstable_by(f64::total_cmp);
    let threshold = 50.0_f64.max(data[(count - 1) / 2] + data[count / 2]);
    let mean = data.iter().sum::<f64>() / count as f64;
    let slow = count.div_ceil(100);
    let slow_mean = data[count - slow..].iter().sum::<f64>() / slow as f64;
    Ok(Metrics {
        source: basename(&name).to_owned(),
        count,
        fps: 1000. / mean,
        low: 1000. / slow_mean,
        mean,
        p99: data[(99 * count).div_ceil(100) - 1],
        peaks,
        threshold,
        spikes: data.iter().filter(|&&ms| ms > threshold).count(),
    })
}

fn history() -> Result<Vec<Report>, String> {
    let path = play::root()?.join("frame-reports.json");
    match File::open(path) {
        Ok(file) => read_reports(file),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn window_targets() -> Result<Vec<CaptureTarget>, String> {
    use std::collections::BTreeSet;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: EnumWindows calls us synchronously with the pointer below.
        unsafe {
            if IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowThreadProcessId(window, &mut pid) != 0
                && pid != 0
            {
                (*(data as *mut BTreeSet<u32>)).insert(pid);
            }
        }
        1
    }
    let mut ids = BTreeSet::<u32>::new();
    // SAFETY: ids lives until enumeration completes and only visit accesses it.
    if unsafe { EnumWindows(Some(visit), std::ptr::from_mut(&mut ids) as LPARAM) } == 0 {
        return Err("Açık pencereler okunamadı.".into());
    }
    let mut rows = Vec::new();
    for pid in ids {
        let Ok(target) = play::Target::get(pid) else {
            continue;
        };
        let (Some(path), Ok(started)) = (target.path(), target.started()) else {
            continue;
        };
        let name = basename(&path);
        if target.running()
            && !name.eq_ignore_ascii_case("winopt.exe")
            && !name.eq_ignore_ascii_case("winopt-cli.exe")
        {
            rows.push(CaptureTarget {
                pid,
                started,
                name: name.into(),
            });
        }
    }
    rows.sort_by_cached_key(|row| row.name.to_lowercase());
    Ok(rows)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let structured = args.first().is_some_and(|s| s == "--json");
    let args = if structured { &args[1..] } else { args };
    match args {
        [f] if f=="--processes" && structured=>println!("{}",serde_json::to_string(&window_targets()?).map_err(err)?),
        [f] if f=="--processes"=>{
            let mut rows=play::processes()?;
            rows.sort_by_key(|(_,name)|name.to_lowercase());
            for (pid,name) in rows{
                if pid!=std::process::id()&&play::Target::get(pid).is_ok(){println!("{pid} • {name}")}
            }
        },
        [f,pid,yes] if f=="--capture"&&yes=="--yes"=>save(capture(pid,None)?,false,structured)?,
        [f,pid,flag,started,yes] if f=="--capture"&&flag=="--started"&&yes=="--yes"=>
            save(capture(pid,Some(started.parse().map_err(|_|"Başlangıç zamanı geçersiz.")?))?,false,structured)?,
        [f,path] if f=="--import"=>save(parse(File::open(path).map_err(err)?)?,true,structured)?,
        [f,pair] if f=="--compare"=>println!("{}",comparison(&history()?,Some(pair))?),
        [f,path,..] if f=="--export"&&args.len()<=3=>{
            let text=comparison(&history()?,args.get(2).map(String::as_str))?;
            if !Path::new(path).extension().is_some_and(|s|s.eq_ignore_ascii_case("txt")){return Err("Yeni bir .txt dosyası seçin.".into())}
            File::create_new(path).and_then(|mut file|file.write_all(text.as_bytes()).and_then(|_|file.sync_all())).map_err(err)?;
            println!("Rapor kaydedildi • {path}");
        },
        [arg] if arg == "--history" => {
            let reports = history()?;
            if structured {return emit(&reports)}
            if reports.is_empty() {
                println!("Henüz kaydedilmiş ölçüm yok.");
            }
            for (i, r) in reports.iter().enumerate() {
                println!("#{} • {}",i+1,r.label());
                let previous = reports[i + 1..]
                    .iter()
                    .find(|p| r.metrics.matches(&p.metrics));
                println!("{}",r.metrics.summary(previous.map(|p| &p.metrics)));
            }
        }
        [path] if !path.starts_with('-') => {
            let metrics = parse(File::open(path).map_err(|e| format!("{path}: {e}"))?)?;
            let reports = history().unwrap_or_else(|e| {
                eprintln!("Geçmiş okunamadı. {e}");
                Vec::new()
            });
            if structured{
                let mut all=reports;
                all.insert(0,Report{time:chrono::Utc::now().to_rfc3339(),imported:true,metrics});
                all.truncate(30);
                return emit(&all)
            }
            let previous = reports.iter().find(|p| metrics.matches(&p.metrics));
            println!("{}",metrics.summary(previous.map(|p| &p.metrics)));
            if let Some(r) = previous {
                println!("Referans • {}", r.label());
            }
            println!("Eşik, 50 ms ile medyan kare süresinin iki katından büyük olanıdır.");
            println!("Kare sırasına göre {BUCKETS} bölümün tepe süreleri (ms)");
            for chunk in metrics.peaks.chunks(10) {
                println!(
                    "{}",
                    chunk
                        .iter()
                        .map(|v| format!("{v:.2}"))
                        .collect::<Vec<_>>()
                        .join(" • ")
                );
            }
        }
        _ => return Err("frames DOSYA.csv | --history | --import DOSYA.csv | --processes | --capture PID --yes | --compare 1,2 | --export RAPOR.txt [1,2]".into()),
    }
    Ok(())
}

fn err(e: impl ToString) -> String {
    e.to_string()
}
fn emit(reports: &[Report]) -> Result<(), String> {
    println!("{}", serde_json::to_string(reports).map_err(err)?);
    Ok(())
}
fn save(metrics: Metrics, imported: bool, structured: bool) -> Result<(), String> {
    if !metrics.valid() {
        return Err("Geçersiz ölçüm.".into());
    }
    let _guard = play::lock("frame-reports.lock")?;
    let mut reports = history()?;
    let previous = reports.iter().find(|r| metrics.matches(&r.metrics));
    if !structured {
        println!("{}", metrics.summary(previous.map(|r| &r.metrics)));
    }
    reports.insert(
        0,
        Report {
            time: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            imported,
            metrics,
        },
    );
    reports.truncate(30);
    let bytes = serde_json::to_vec(&reports).map_err(err)?;
    if bytes.len() as u64 > MAX_HISTORY {
        return Err("Ölçüm geçmişi çok büyük.".into());
    }
    play::replace(&play::root()?.join("frame-reports.json"), &bytes)?;
    if structured {
        return emit(&reports);
    }
    println!("Ölçüm geçmişine kaydedildi.");
    Ok(())
}
const NAME: &str = "PresentMon-2.6.1-x64.exe";
const SHA: &str = "809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A";
const MAX_EXE: u64 = 32 * 1024 * 1024;
fn verify(data: &[u8]) -> Result<(), String> {
    if format!("{:X}", Sha256::digest(data)) != SHA {
        return Err("PresentMon SHA-256 doğrulaması başarısız.".into());
    }
    Ok(())
}
fn presentmon(system: &Path) -> Result<(PathBuf, File), String> {
    let dir = play::root()?.join("PresentMon");
    fs::create_dir_all(&dir).map_err(err)?;
    let dir = crate::games::directory(&dir).ok_or("Geçersiz PresentMon klasörü.")?;
    let path = dir.join(NAME);
    if !path.try_exists().map_err(err)? {
        let output = Command::new(system.join("curl.exe"))
            .creation_flags(0x08000000)
            .args([
                "--disable",
                "-fsSL",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-time",
                "45",
                "--max-filesize",
                &MAX_EXE.to_string(),
                &format!(
                    "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.1/{NAME}"
                ),
            ])
            .current_dir(system)
            .stdin(Stdio::null())
            .output()
            .map_err(err)?;
        if !output.status.success() {
            return Err(format!(
                "PresentMon indirilemedi. {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        verify(&output.stdout)?;
        File::create_new(&path)
            .and_then(|mut f| f.write_all(&output.stdout).and_then(|_| f.sync_all()))
            .map_err(err)?;
    }
    // Keep a read-only lock on this exact image across process creation.
    let mut image = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
        .map_err(err)?;
    let meta = image.metadata().map_err(err)?;
    if !meta.is_file() || meta.len() > MAX_EXE || meta.file_type().is_symlink() {
        return Err("Geçersiz PresentMon dosyası.".into());
    }
    let mut bytes = Vec::new();
    image.read_to_end(&mut bytes).map_err(err)?;
    verify(&bytes)?;
    Ok((path, image))
}
fn capture(pid: &str, expected: Option<u64>) -> Result<Metrics, String> {
    let pid = pid.parse().map_err(|_| "Geçerli bir PID girin.")?;
    let target = play::Target::get(pid)?;
    if let Some(started) = expected
        && target.started()? != started
    {
        return Err("Seçilen işlem değişti. Listeyi yenileyip oyunu tekrar seçin.".into());
    }
    if !target.running() {
        return Err("İşlem kapandı. Listeyi yenileyin.".into());
    }
    let system =
        PathBuf::from(env::var_os("SystemRoot").ok_or("Windows dizini yok.")?).join("System32");
    let (path, _image) = presentmon(&system)?;
    if !target.running() {
        return Err("İşlem kapandı. Listeyi yenileyin.".into());
    }
    let mut child = Command::new(path)
        .creation_flags(0x08000000)
        .current_dir(system)
        .args([
            "--process_id",
            &pid.to_string(),
            "--timed",
            "30",
            "--terminate_after_timed",
            "--session_name",
            &format!(
                "WinOpt-{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_micros()
            ),
            "--output_stdout",
            "--no_console_stats",
            "--v1_metrics",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .map_err(err)?;
    let stdout = child.stdout.take().ok_or("Ölçüm kanalı açılamadı.")?;
    let stderr = child.stderr.take().ok_or("Hata kanalı açılamadı.")?;
    let reader = thread::spawn(move || parse(stdout));
    let errors = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.take(65536).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(55) => {
                thread::sleep(Duration::from_millis(100))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result
                    .err()
                    .map(err)
                    .unwrap_or("Ölçüm zaman aşımına uğradı.".into()));
            }
        }
    };
    let detail = errors.join().unwrap_or_default();
    if !code.success() {
        return Err(format!(
            "Yakalama başarısız. Yönetici veya performans günlüğü izni gerekebilir.\n{detail}"
        ));
    }
    reader.join().map_err(|_| "Ölçüm okunamadı.")?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_selection_stops_before_presentmon() {
        let pid = std::process::id();
        let started = play::Target::get(pid).unwrap().started().unwrap();
        assert!(started > 0);
        let error = capture(&pid.to_string(), Some(started + 1)).unwrap_err();
        assert!(error.contains("işlem değişti"));
    }
    use serde_json::json;
    #[test]
    fn handles_quotes_and_filters_by_application_pid_and_swap() {
        for col in ["MsBetweenPresents", "FrameTime"] {
            let csv = format!(
                "\u{feff}Application,ProcessID,SwapChainAddress,{col}\n{}\"a,b.exe\",42,1,100\nother,42,1,20\n\"a,b.exe\",42,2,20\n\"a,b.exe\",52,1,20\n\"a,b.exe\",42,1,NaN\n",
                "\"a,b.exe\",42,1,10\n".repeat(99)
            );
            let m = parse(csv.as_bytes()).unwrap();
            assert_eq!(m.source, "a,b.exe");
            assert_eq!(m.count, 100);
            assert_eq!(m.low, 10.);
            assert_eq!(m.p99, 10.);
            assert!((m.fps - 1000. / 10.9).abs() < 1e-6);
        }
    }

    fn fixture(name: &str, normal: i32) -> Metrics {
        let mut csv = String::from("Application,FrameTime\n");
        for i in 0..120 {
            let value = match i {
                9 => 90,
                66 => 50,
                _ => normal,
            };
            csv.push_str(&format!("{name},{value}\n"));
        }
        parse(csv.as_bytes()).unwrap()
    }
    #[test]
    fn comparison_round_trip_preserves_csharp_time_and_requires_matching_sources() {
        let reports = ["Demo.exe", "other.exe", "demo.exe"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Report {
                time: "2026-12-12T18:00:00+03:00".into(),
                imported: i == 0,
                metrics: fixture(name, 10 + i as i32),
            })
            .collect::<Vec<_>>();
        let bytes = serde_json::to_vec(&reports).unwrap();
        let rows = read_reports(bytes.as_slice()).unwrap();
        assert_eq!(rows[0].time, reports[0].time);
        assert!(
            comparison(&rows, None)
                .unwrap()
                .contains("Referansa göre fark")
        );
        assert!(comparison(&rows, Some("1,3")).unwrap().contains("Canlı"));
        for pair in ["1,1", "1,2", "0,3", "4,1", "0", "1,a"] {
            assert!(comparison(&rows, Some(pair)).is_err());
        }
        assert!(verify(b"not PresentMon").is_err());
    }
    #[test]
    fn envelope_preserves_slow_frames_and_threshold_is_strict() {
        let m = fixture(r"C:\Games\demo.exe", 10);
        assert_eq!(m.source, "demo.exe");
        assert_eq!(m.peaks.len(), 60);
        assert_eq!(m.peaks[4], 90.);
        assert_eq!(m.peaks[33], 50.);
        assert_eq!(m.peaks[59], 10.);
        assert_eq!(m.spikes, 1);
        assert_eq!(m.threshold, 50.);
        let slow = fixture("DEMO.EXE", 45);
        assert_eq!(slow.threshold, 90.);
        assert_eq!(slow.spikes, 0);
        assert!(m.matches(&slow));
        assert!(!fixture("", 10).matches(&fixture("", 10)));
    }
    #[test]
    fn rejects_unusable_or_unbounded_input() {
        for input in [
            "Application,FrameTime\na,1\n",
            "App,Other\na,1\n",
            "FrameTime\nNaN\n0\n-1\n1e-308\n86400001\n",
        ] {
            assert!(parse(input.as_bytes()).is_err());
        }
        let mut csv = String::from("ProcessID,FrameTime\n");
        for pid in 0..4097 {
            csv.push_str(&format!("{pid},10\n"));
        }
        assert!(parse(csv.as_bytes()).unwrap_err().contains("zinciri"));
        assert!(read_reports(vec![b' '; MAX_HISTORY as usize + 1].as_slice()).is_err());
    }
    #[test]
    fn csharp_history_is_bounded_and_skips_invalid_rows() {
        let row = json!({"Time":"2026-12-12T20:00:00+03:00","Imported":true,
          "Metrics":{"Source":"demo.exe","Count":100,"Fps":100.0,"Low":100.0,"Mean":10.0,
          "P99":10.0,"Peaks":vec![10;60],"Spikes":0,"Threshold":50.0}});
        let mut reports = vec![json!(null), json!({}), json!({"Metrics":{"Count":100}})];
        assert!(
            read_reports(json!(reports).to_string().as_bytes())
                .unwrap()
                .is_empty()
        );
        reports.extend(vec![row; 31]);
        assert_eq!(
            read_reports(json!(reports).to_string().as_bytes())
                .unwrap()
                .len(),
            30
        );
    }
}
