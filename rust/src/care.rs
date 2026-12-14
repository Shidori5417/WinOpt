use std::{collections::BTreeMap, path::PathBuf, process::Stdio};

type Result<T = ()> = std::result::Result<T, String>;

use crate::driver_model::inf;
fn revision(s: &str) -> bool {
    let Some((id, rev)) = s.split_once(':') else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
        && rev.bytes().all(|c| c.is_ascii_digit())
        && rev.parse::<i32>().is_ok()
}
use crate::console::system_tool as tool;
fn export(name: &str, folder: Option<&str>, expected: Option<&str>) -> Result {
    if !inf(name) {
        return Err("Sürücü adı oem123.inf biçiminde olmalı.".into());
    }
    if let Some(key) = expected
        && (key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
            || !crate::inventory::driver_rows()?
                .iter()
                .any(|d| d.inf == name && d.fingerprint() == key))
    {
        return Err("Seçilen sürücü değişti. Listeyi yenileyin.".into());
    }
    let dest = match folder {
        Some(path) if std::path::Path::new(path).is_absolute() => PathBuf::from(path)
            .canonicalize()
            .map_err(|e| e.to_string())?,
        Some(_) => return Err("Tam hedef klasör yolu gerekiyor.".into()),
        None => super::local()?.join("drivers"),
    };
    let root = dest.join(format!(
        "WinOpt-{name}-{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%f")
    ));
    std::fs::create_dir_all(&dest)
        .and_then(|_| std::fs::create_dir(&root))
        .map_err(|e| e.to_string())?;
    let result = tool("pnputil.exe")?
        .args(["/export-driver", name])
        .arg(&root)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success()
        || !std::fs::read_dir(&root)
            .map_err(|e| e.to_string())?
            .flatten()
            .any(|f| {
                f.path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("inf"))
                    && f.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
            })
    {
        return Err(format!(
            "Yedek doğrulanamadı. Yönetici iznini ve paket adını kontrol edin. {}\n{}",
            root.display(),
            String::from_utf8_lossy(&result.stdout)
        ));
    }
    println!("Sürücü paketi yedeklendi • {}", root.display());
    Ok(())
}

#[path = "driver_updates.rs"]
mod driver_updates;
fn updates(online: bool, key: Option<&str>) -> Result {
    if key.is_some_and(|id| !revision(id)) {
        return Err("Teklif kimliği GUID:sürüm biçiminde olmalı.".into());
    }
    driver_updates::run(online, key, false)
}

fn maintenance(args: &[&str]) -> Result {
    let result = crate::maintenance::run(args, &std::sync::atomic::AtomicU8::new(255))?;
    println!("{result}");
    Ok(())
}
fn stability(critical: u32, system: u32, apps: u32, days: u32) -> u32 {
    let weighted = 20 * critical + 2 * (system - critical) + 5 * apps;
    100u32.saturating_sub((weighted + days / 2) / days)
}

fn health(args: &[&str]) -> Result {
    let json = args.first() == Some(&"--json");
    let args = if json { &args[1..] } else { args };
    let (mut days, mut filter, mut search) = (7, "all", String::new());
    for pair in args.chunks(2) {
        match pair {
            ["--days", n] => {
                days = n
                    .parse::<u32>()
                    .ok()
                    .filter(|d| (1..=365).contains(d))
                    .ok_or("Gün sayısı 1–365 olmalı.")?
            }
            [
                "--filter",
                f @ ("critical" | "system" | "crash" | "hang" | "all"),
            ] => filter = f,
            ["--search", q] => search = q.to_lowercase(),
            _ => {
                return Err(
                    "health [--days 7] [--filter all|critical|system|crash|hang] [--search metin]"
                        .into(),
                );
            }
        }
    }
    if json && (filter != "all" || !search.is_empty()) {
        return Err("JSON raporu tüm olayları içerir. Yalnızca --days kullanın.".into());
    }
    let overview = crate::inventory::overview()?;
    let mut events = Vec::new();
    let mut errors = Vec::new();
    let data = crate::events::health(days);
    let mut counters = [0u32; 2];
    let mut critical = 0;

    let mut groups = BTreeMap::new();
    let mut rows = Vec::new();
    let mut tips = std::collections::BTreeSet::new();
    for e in &data {
        if let Some(err) = e["error"].as_str() {
            errors.push(err.to_string());
            continue;
        }
        let app = e["app"].as_str().unwrap_or_default();
        let source = e["src"].as_str().unwrap_or_default();
        let id = e["id"].as_u64().unwrap_or_default();
        let slot = usize::from(!app.is_empty());
        counters[slot] += 1;
        if counters[slot] > 1000 {
            continue;
        }
        let kind = match (slot, id, e["critical"].as_bool()) {
            (1, 1000, _) => "crash",
            (1, _, _) => "hang",
            (_, _, Some(true)) => "critical",
            _ => "system",
        };
        let name = if slot == 1 { app } else { source };
        critical += u32::from(kind == "critical");
        let label = match kind {
            "crash" => "Çökme",
            "hang" => "Donma",
            "critical" => "Kritik",
            _ => "Sistem",
        };
        if json {
            events.push(crate::health_report::Event {
                time: e["time"].as_str().unwrap_or_default().to_owned(),
                kind: kind.into(),
                name: name.into(),
                id,
            });
        } else {
            let row = format!(
                "{}  {label}  •  {name}  •  {id}",
                e["time"].as_str().unwrap_or_default()
            );
            if !(filter == "all" || filter == kind || filter == "system" && slot == 0)
                || !row.to_lowercase().contains(&search)
            {
                continue;
            }
            rows.push(row);
            *groups.entry(format!("{name} ({id})")).or_insert(0usize) += 1;
        }
        let tip = match (source.to_ascii_lowercase().as_str(), id) {
            ("disk", 7) | ("ntfs" | "microsoft-windows-ntfs", 55) => {
                "Depolama hatası. Yedeklerinizi kontrol edip disk sağlığını inceleyin."
            }
            ("microsoft-windows-whea-logger", 18) => {
                "Donanım hatası. WHEA kaydını ve üretici tanı araçlarını inceleyin."
            }
            ("microsoft-windows-kernel-power", 41) => {
                "Beklenmeyen kapanma. Önceki hataları ve mavi ekran kodunu inceleyin."
            }
            ("service control manager", 7026) => {
                "Başlangıç sürücüsü yüklenemedi. Aygıt Yöneticisi’ni kontrol edin."
            }
            _ => continue,
        };
        tips.insert(tip);
    }
    let truncated = counters.iter().any(|v| *v > 1000);
    let score = (!truncated && errors.is_empty())
        .then(|| stability(critical, counters[0], counters[1], days));
    if json {
        events.sort_by(|a, b| b.time.cmp(&a.time));
        let report = crate::health_report::Report {
            days,
            captured: chrono::Local::now().format("%H:%M:%S").to_string(),
            score,
            truncated,
            errors,
            overview,
            tips: tips.into_iter().map(str::to_owned).collect(),
            events,
        };
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    for line in overview.iter().chain(&errors) {
        println!("{line}")
    }
    println!("Son {days} gün • {} eşleşme", rows.len());
    if truncated {
        println!("Her günlük için en yeni 1000 olay incelendi.")
    }
    if score.is_none() {
        println!("Günlükler eksik olduğundan kararlılık puanı hesaplanamadı.");
    } else {
        println!(
            "WinOpt kararlılık tahmini • {}/100\nTüm kayıtlar üzerinden günlük ortalama kesinti • Kritik olay 20, sistem hatası 2, çökme veya donma 5 puan.",
            stability(critical, counters[0], counters[1], days)
        );
    }
    for tip in tips {
        println!("• {tip}")
    }
    let mut ranks = groups.into_iter().collect::<Vec<_>>();
    ranks.sort_by_key(|g| std::cmp::Reverse(g.1));
    for (name, n) in ranks.into_iter().filter(|g| g.1 > 1).take(5) {
        println!("Tekrarlanan • {name} × {n}")
    }
    rows.sort_unstable();
    for row in rows.iter().rev() {
        println!("{row}")
    }
    Ok(())
}

pub(super) fn run(cmd: &str, args: &[&str]) -> Result {
    match (cmd, args) {
        ("health", _) => health(args),
        ("maintenance", _) => maintenance(args),
        ("drivers", []) => crate::inventory::drivers(false),
        ("drivers", ["--json"]) => crate::inventory::drivers(true),
        ("drivers", [op @ ("--scan" | "--cached"), "--json"]) => {
            driver_updates::run(*op == "--scan", None, true)
        }
        ("drivers", ["--export", name, path, "--expected", key, "--yes"]) => {
            export(name, Some(path), Some(key))
        }
        ("drivers", ["--export", name, "--yes"]) => export(name, None, None),
        ("drivers", ["--export", name, path, "--yes"]) => export(name, Some(path), None),
        ("drivers", ["--scan"]) => updates(true, None),
        ("drivers", ["--cached"]) => updates(false, None),
        ("drivers", ["--install", id, "--yes"]) => updates(true, Some(id)),
        ("recovery", [] | ["points"]) => crate::recovery::list(false),
        ("recovery", ["points", "--json"]) => crate::recovery::list(true),
        ("recovery", ["point", "--yes"]) => crate::recovery::create(),
        ("recovery", ["enable", "--yes"]) => crate::recovery::enable(),
        ("recovery", ["wizard", "--yes"]) => {
            tool("rstrui.exe")?
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())?;
            println!("Geri yükleme sihirbazı açıldı.");
            Ok(())
        }
        _ => Err("Geçersiz seçenek veya --yes onayı eksik.".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stability_uses_daily_average_and_rounds_half_up() {
        assert_eq!(stability(0, 0, 0, 1), 100);
        assert_eq!(stability(1, 2, 1, 2), 86);
        assert_eq!(stability(6, 6, 0, 1), 0);
    }
    #[test]
    fn driver_identity() {
        assert!(inf("OEM34.INF"));
        for bad in [
            "oem.inf",
            "oem-1.inf",
            "../oem4.inf",
            "oem*.inf",
            "oem0.inf /delete-driver",
        ] {
            assert!(!inf(bad))
        }
        assert!(revision("AABBCCDD-0123-5678-90AB-CDEF01234567:23"));
        assert!(!revision("AABBCCDD-0123-5678-90AB-CDEF01234567:*"));
    }
    #[test]
    fn reject_unconfirmed_actions() {
        for (cmd, args) in [
            ("drivers", vec!["--export", "oem1.inf"]),
            ("drivers", vec!["--install", "id"]),
            ("maintenance", vec!["repair-image"]),
            ("maintenance", vec!["repair-files"]),
            ("recovery", vec!["point"]),
            ("recovery", vec!["enable"]),
            ("recovery", vec!["wizard"]),
            ("health", vec!["--days", "366"]),
        ] {
            assert!(run(cmd, &args).is_err());
        }
    }
}
