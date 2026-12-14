//! PresentMon CSV analysis and read-only access to existing WinOpt frame reports.
use chrono::{DateTime, Local};
use serde::Deserialize;
use std::{collections::HashMap, env, fs::File, io::Read, path::PathBuf};

const BUCKETS: usize = 60;
const MAX_HISTORY: u64 = 512 * 1024;
const UNNAMED: &str = "Kayıt";

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct Metrics {
    source: String,
    count: usize,
    fps: f64,
    low: f64,
    mean: f64,
    p99: f64,
    peaks: Vec<f64>,
    spikes: usize,
    threshold: f64,
}

fn basename(s: &str) -> &str {
    let name = s.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    if name.trim().is_empty()
        || name.encode_utf16().count() > 255
        || name.chars().any(char::is_control)
    {
        UNNAMED
    } else {
        name
    }
}

fn valid_interval(ms: f64) -> bool {
    ms > 0. && ms <= 86_400_000. && (1000. / ms).is_finite()
}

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

impl Metrics {
    fn valid(&self) -> bool {
        self.count >= 100
            && self.spikes <= self.count
            && self.threshold >= 50.
            && self.peaks.len() == BUCKETS
            && self.peaks.iter().all(|&x| valid_interval(x))
            && self.fps > 0.
            && self.low > 0.
            && valid_interval(self.mean)
            && valid_interval(self.p99)
            && basename(&self.source) == self.source
    }
    fn matches(&self, reference: &Self) -> bool {
        self.source != UNNAMED && self.source.to_lowercase() == reference.source.to_lowercase()
    }
    fn show(&self, reference: Option<&Self>) {
        let peak = self.peaks.iter().copied().fold(0.0_f64, f64::max);
        println!(
            "{} • {} kare aralığı\nOrtalama {:.1} FPS • %1 düşük {:.1} FPS\nKare süresi {:.2} ms • P99 {:.2} ms",
            self.source, self.count, self.fps, self.low, self.mean, self.p99
        );
        println!(
            "Olası takılma • {:.2} ms eşiğini aşan {} kare aralığı • En uzun {peak:.2} ms",
            self.threshold, self.spikes
        );
        if let Some(first) = reference.filter(|first| self.matches(first)) {
            println!(
                "Önceki ölçüme göre fark • Ortalama {:+.1} FPS • %1 düşük {:+.1} FPS • P99 {:+.2} ms",
                self.fps - first.fps,
                self.low - first.low,
                self.p99 - first.p99
            );
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Report {
    time: String,
    imported: bool,
    metrics: Metrics,
}

fn read_reports(input: impl Read) -> Result<Vec<Report>, String> {
    let mut data = String::new();
    input
        .take(MAX_HISTORY + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_HISTORY {
        return Err("Ölçüm geçmişi çok büyük.".into());
    }
    let reports: Option<Vec<serde_json::Value>> =
        serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    Ok(reports
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let mut report: Report = serde_json::from_value(row).ok()?;
            if !report.metrics.valid() {
                return None;
            }
            report.time = DateTime::parse_from_rfc3339(&report.time)
                .ok()?
                .with_timezone(&Local)
                .format("%d.%m.%Y %H:%M:%S")
                .to_string();
            Some(report)
        })
        .take(30)
        .collect())
}

fn history() -> Result<Vec<Report>, String> {
    let path = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Kullanıcı klasörü bulunamadı.")?)
        .join(r"WinOpt\frame-reports.json");
    match File::open(path) {
        Ok(file) => read_reports(file),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [arg] if arg == "--history" => {
            let reports = history()?;
            if reports.is_empty() {
                println!("Henüz kaydedilmiş ölçüm yok.");
            }
            for (i, r) in reports.iter().enumerate() {
                println!("{} • {}", r.time, if r.imported { "CSV" } else { "Canlı" });
                let previous = reports[i + 1..]
                    .iter()
                    .find(|p| r.metrics.matches(&p.metrics));
                r.metrics.show(previous.map(|p| &p.metrics));
            }
        }
        [path] if !path.starts_with('-') => {
            let metrics = parse(File::open(path).map_err(|e| format!("{path}: {e}"))?)?;
            let reports = history().unwrap_or_else(|e| {
                eprintln!("Geçmiş okunamadı. {e}");
                Vec::new()
            });
            let previous = reports.iter().find(|p| metrics.matches(&p.metrics));
            metrics.show(previous.map(|p| &p.metrics));
            if let Some(r) = previous {
                println!("Referans • {}", r.time);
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
        _ => return Err("frames DOSYA.csv | --history".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
