//! Plan from snapshots, persist before each write, verify, and undo in reverse order.
use crate::actions::adapter::Restarts;
use crate::{actions, catalog};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, ErrorKind, IsTerminal, Write},
    path::{Path, PathBuf},
};
use winreg::{RegKey, RegValue, enums::*};

type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn split(path: &str) -> Result<(RegKey, &str)> {
    let (hive, sub) = path.split_once('\\').ok_or("Kayıt yolu eksik")?;
    if sub.is_empty()
        || sub.contains('\0')
        || sub.contains("{adapter.")
        || sub.split('\\').any(str::is_empty)
    {
        return Err("Geçersiz veya çözümlenmemiş kayıt yolu".into());
    }
    let root = match hive.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKU" | "HKEY_USERS" => HKEY_USERS,
        "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        _ => return Err("Bilinmeyen kayıt kökü".into()),
    };
    Ok((RegKey::predef(root), sub))
}

pub(crate) fn encode(v: &Value) -> Result<RegValue> {
    let data = &v["value"];
    let number = || catalog::integer(data).ok_or("Geçersiz sayı");
    let (vtype, bytes) = match field(v, "kind") {
        "DWord" => {
            let n = number()?;
            if !(i32::MIN as i64..=u32::MAX as i64).contains(&n) {
                return Err("DWord aralık dışında".into());
            }
            (REG_DWORD, (n as u32).to_le_bytes().to_vec())
        }
        "QWord" => (REG_QWORD, number()?.to_le_bytes().to_vec()),
        "Binary" => {
            let bytes = if let Some(items) = data.as_array() {
                items
                    .iter()
                    .map(|v| {
                        catalog::integer(v)
                            .and_then(|i| u8::try_from(i).ok())
                            .ok_or("Geçersiz bayt")
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?
            } else {
                let hex = data
                    .as_str()
                    .ok_or("İkili veri eksik")?
                    .replace([',', ' '], "");
                if !hex.is_ascii() || hex.len() % 2 != 0 {
                    return Err("Geçersiz hex".into());
                }
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(err))
                    .collect::<Result<Vec<_>>>()?
            };
            (REG_BINARY, bytes)
        }
        kind @ ("String" | "ExpandString" | "MultiString") => {
            let (ty, items) = match kind {
                "MultiString" => (
                    REG_MULTI_SZ,
                    data.as_array()
                        .map(Vec::as_slice)
                        .unwrap_or(std::slice::from_ref(data)),
                ),
                "ExpandString" => (REG_EXPAND_SZ, std::slice::from_ref(data)),
                _ => (REG_SZ, std::slice::from_ref(data)),
            };
            let mut units = Vec::new();
            for item in items {
                let s = item
                    .as_str()
                    .filter(|s| !s.contains('\0'))
                    .ok_or("Geçersiz kayıt metni")?;
                units.extend(s.encode_utf16());
                units.push(0u16);
            }
            if kind == "MultiString" {
                if units.is_empty() {
                    units.push(0);
                }
                units.push(0);
            }
            (ty, units.into_iter().flat_map(u16::to_le_bytes).collect())
        }
        _ => return Err("Desteklenmeyen kayıt türü".into()),
    };
    Ok(RegValue { vtype, bytes })
}

pub(crate) fn snapshot(raw: &RegValue) -> Result<Value> {
    let b = raw.bytes.as_slice();
    let (kind, value) = match raw.vtype {
        REG_DWORD => (
            "DWord",
            json!(u32::from_le_bytes(b.try_into().map_err(err)?)),
        ),
        REG_QWORD => (
            "QWord",
            json!(i64::from_le_bytes(b.try_into().map_err(err)?)),
        ),
        REG_BINARY => (
            "Binary",
            json!(b.iter().map(|x| format!("{x:02X}")).collect::<String>()),
        ),
        REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ => {
            if !b.len().is_multiple_of(2) {
                return Err("Bozuk UTF-16 kayıt verisi".into());
            }
            let utf16: Vec<_> = b
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            let s = String::from_utf16(&utf16).map_err(err)?;
            let s = s.trim_end_matches('\0');
            match raw.vtype {
                REG_MULTI_SZ => (
                    "MultiString",
                    json!(s.split_terminator('\0').collect::<Vec<_>>()),
                ),
                REG_EXPAND_SZ => ("ExpandString", json!(s)),
                _ => ("String", json!(s)),
            }
        }
        _ => return Err("Kayıt türü desteklenmiyor, değer korundu".into()),
    };
    let state = json!({"exists":true,"keyExisted":true,"kind":kind,"value":value});
    if encode(&state)?.bytes != b {
        return Err("Kayıpsız yedeklenemeyen kayıt değeri korundu".into());
    }
    Ok(state)
}

pub(crate) fn detect(a: &Value) -> Result<(bool, Value)> {
    if !catalog::valid_action(a) || a.get("forEach").is_some() {
        return Err("Geçersiz veya çözümlenmemiş eylem".into());
    }
    if a["type"] == "startupEntry" {
        return crate::startup::detect(a);
    }
    if a["type"] != "registry" {
        return actions::detect(a);
    }
    let desired = encode(a)?;
    let (root, sub) = split(field(a, "path"))?;
    let name = field(a, "name");
    if name.contains('\0') {
        return Err("Geçersiz kayıt adı".into());
    }
    let key = match root.open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY) {
        Ok(k) => k,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Ok((false, json!({"exists":false,"keyExisted":false})));
        }
        Err(e) => return Err(err(e)),
    };
    match key.get_raw_value(name) {
        Ok(raw) => Ok((
            raw.vtype == desired.vtype && raw.bytes == desired.bytes,
            snapshot(&raw)?,
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            Ok((false, json!({"exists":false,"keyExisted":true})))
        }
        Err(e) => Err(err(e)),
    }
}

fn remove_empty(root: &RegKey, sub: &str) -> Result<()> {
    let key = root
        .open_subkey_with_flags(sub, KEY_READ | KEY_WOW64_64KEY)
        .map_err(err)?;
    let info = key.query_info().map_err(err)?;
    if info.sub_keys == 0 && info.values == 0 {
        drop(key);
        root.delete_subkey_with_flags(sub, KEY_WOW64_64KEY)
            .map_err(err)?;
    }
    Ok(())
}

pub(crate) fn write(a: &Value, before: Option<&Value>) -> Result<()> {
    write_tracked(a, before).map(|_| ())
}

// Only a successful RegCreateKeyEx disposition can explain a missing key
// becoming present between two approved writes in this batch.
fn write_tracked(a: &Value, before: Option<&Value>) -> Result<bool> {
    if a["type"] == "startupEntry" {
        return crate::startup::write(a, before).map(|_| false);
    }
    if a["type"] != "registry" {
        return actions::write(a, before).map(|_| false);
    }
    let (root, sub) = split(field(a, "path"))?;
    let name = field(a, "name");
    if let Some(old) = before
        && old["exists"] == false
    {
        let key = root
            .open_subkey_with_flags(sub, KEY_SET_VALUE | KEY_WOW64_64KEY)
            .map_err(err)?;
        key.delete_value(name).map_err(err)?;
        drop(key);
        if old["keyExisted"] == false {
            remove_empty(&root, sub)?;
            if let Some(parent) = a["removeKeyOnRevert"].as_str()
                && field(a, "path")
                    .rsplit_once('\\')
                    .is_some_and(|(p, _)| p.eq_ignore_ascii_case(parent))
                && let Some((p, _)) = sub.rsplit_once('\\')
            {
                remove_empty(&root, p)?;
            }
        }
        return Ok(false);
    }
    let value = encode(before.unwrap_or(a))?;
    let (key, disposition) = root
        .create_subkey_with_flags(sub, KEY_SET_VALUE | KEY_WOW64_64KEY)
        .map_err(err)?;
    key.set_raw_value(name, &value).map_err(err)?;
    Ok(matches!(disposition, REG_CREATED_NEW_KEY))
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Entry {
    tweak_id: String,
    key: String,
    label: String,
    refresh: String,
    action: Value,
    before: Value,
    verified: bool,
    applied_at: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    format: u32,
    created_at: String,
    label: String,
    windows_build: String,
    user: String,
    entries: Vec<Entry>,
    #[serde(default)]
    reverted_entries: Vec<Entry>,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn unique() -> String {
    format!(
        "{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    )
}

fn save(path: &Path, j: &Journal) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", unique()));
    let mut f = fs::File::create_new(&tmp).map_err(err)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut f, j).map_err(err)?;
        f.sync_all().map_err(err)?;
        drop(f);
        fs::rename(&tmp, path).map_err(err)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn read(path: &Path) -> Result<Journal> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Yalnızca etkin JSON kayıtları geri alınabilir".into());
    }
    let meta = fs::symlink_metadata(path).map_err(err)?;
    if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
        return Err("Geçersiz geri alma dosyası".into());
    }
    let text = fs::read_to_string(path).map_err(err)?;
    let j: Journal = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(err)?;
    if j.format != 1 || j.entries.iter().any(|e| !e.action.is_object()) {
        return Err("Geçersiz veya desteklenmeyen geri alma kaydı".into());
    }
    Ok(j)
}

fn active(dir: &Path) -> Result<Vec<PathBuf>> {
    if !dir.try_exists().map_err(err)? {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for f in fs::read_dir(dir).map_err(err)? {
        let f = f.map_err(err)?;
        if f.file_type().map_err(err)?.is_file()
            && f.path()
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
        {
            files.push((
                f.metadata().and_then(|m| m.modified()).map_err(err)?,
                f.path(),
            ));
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files.into_iter().map(|(_, path)| path).collect())
}

fn lock(dir: &Path) -> Result<fs::File> {
    fs::create_dir_all(dir).map_err(err)?;
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".winopt.lock"))
        .map_err(err)?;
    f.try_lock()
        .map_err(|e| format!("Başka bir işlem sürüyor veya kilit alınamadı: {e}"))?;
    Ok(f)
}

fn build() -> Result<(u32, String)> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            KEY_READ | KEY_WOW64_64KEY,
        )
        .map_err(err)?;
    let current: String = key.get_value("CurrentBuild").map_err(err)?;
    let revision: u32 = key.get_value("UBR").unwrap_or_default();
    Ok((
        current.parse().map_err(err)?,
        format!("{current}.{revision}"),
    ))
}

fn eligible(t: &Value, build: u32) -> Result<bool> {
    if t["minBuild"].as_u64().is_some_and(|n| n > build as u64) {
        return Ok(false);
    }
    for condition in t["conditions"].as_array().into_iter().flatten() {
        let ok = match condition.as_str() {
            Some("hasBattery") => {
                use windows_sys::Win32::System::Power::{
                    GetSystemPowerStatus, SYSTEM_POWER_STATUS,
                };
                let mut status = SYSTEM_POWER_STATUS::default();
                // SAFETY: status is a writable SYSTEM_POWER_STATUS for the duration of the call.
                unsafe { GetSystemPowerStatus(&mut status) != 0 && status.BatteryFlag & 128 == 0 }
            }
            Some("hasPhysicalAdapter") => crate::actions::adapter::physical(false)?,
            Some("hasWirelessAdapter") => crate::actions::adapter::physical(true)?,
            _ => return Err("Bilinmeyen koşul".into()),
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

fn needs_admin(a: &Value) -> bool {
    match field(a, "type") {
        "registry" => !matches!(
            field(a, "path")
                .split('\\')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase()
                .as_str(),
            "HKCU" | "HKEY_CURRENT_USER"
        ),
        "gpuPreference" => false,
        "startupEntry" => a["source"] == "service",
        _ => true,
    }
}

fn elevated() -> bool {
    // SAFETY: evaluates the effective access token of this calling thread.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

fn confirm(yes: bool) -> Result<()> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err("Onay için etkileşimli terminal veya --yes gerekli".into());
    }
    print!("Devam edilsin mi? (e/h) ");
    io::stdout().flush().map_err(err)?;
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(err)?;
    if matches!(
        line.trim().to_lowercase().as_str(),
        "e" | "evet" | "y" | "yes"
    ) {
        Ok(())
    } else {
        Err("İptal edildi".into())
    }
}

fn plan_tweak(t: &Value, details: bool) -> Result<Vec<Entry>> {
    inspect_tweak(t, Some(details)).map(|(_, entries)| entries)
}
fn inspect_tweak(t: &Value, output: Option<bool>) -> Result<(usize, Vec<Entry>)> {
    let details = output == Some(true);
    let id = field(t, "id");
    let mut entries = Vec::new();
    let mut count = 0;
    for (i, raw) in t["actions"]
        .as_array()
        .ok_or("Eylemler eksik")?
        .iter()
        .enumerate()
    {
        let expanded = if raw["type"] == "registry" && raw.get("forEach").is_none() {
            vec![raw.clone()]
        } else {
            actions::expand(raw)?
        };
        for (n, action) in expanded.into_iter().enumerate() {
            let (mut applied, before) = detect(&action)?;
            if let Some(expected) = action.get("observed") {
                let current = if before["exists"] == false {
                    Some("")
                } else {
                    before["value"].as_str()
                };
                if current.is_none() || current != expected.as_str() {
                    return Err("GPU tercihi değişti. Yeniden tarayın.".into());
                }
                if let Some(mode) = action["gpuMode"].as_u64() {
                    applied = crate::games::mode_matches(current.unwrap_or_default(), mode);
                }
            }
            let label = if action["type"] == "registry" {
                format!("{}\\{}", field(&action, "path"), field(&action, "name"))
            } else {
                format!("{} • {}", field(t, "title"), field(&action, "type"))
            };
            if details {
                println!(
                    "  {} {label} = {before}",
                    if applied { "OK" } else { "FARKLI" }
                );
            }
            count += 1;
            if applied {
                continue;
            }
            validate_before(&action, &before)?;
            entries.push(Entry {
                tweak_id: id.into(),
                key: format!("{id}#{i}@{n}"),
                label,
                refresh: field(t, "refresh").into(),
                action,
                before,
                verified: false,
                applied_at: now(),
            });
        }
    }
    if output.is_none() {
        return Ok((count, entries));
    }
    let state = if count == 0 {
        "YOK"
    } else if entries.is_empty() {
        "OK"
    } else if count == entries.len() {
        "FARKLI"
    } else {
        "KISMİ"
    };
    println!(
        "{state:7} {id:34} {}/{} uygulanmış",
        count - entries.len(),
        count
    );
    Ok((count, entries))
}
#[derive(Clone, Copy)]
enum Status {
    Unavailable,
    Failed,
    Applied,
    Pending,
}
fn summarize(
    rows: impl IntoIterator<Item = (String, String, Status, bool)>,
) -> crate::overview::Catalogs {
    use std::collections::BTreeSet;
    let mut counts = crate::overview::Catalogs::new();
    let mut applicable = BTreeSet::new();
    let mut applied = BTreeSet::new();
    for (catalog, group, status, default) in rows {
        let totals = counts.entry(catalog.clone()).or_default();
        totals.tweaks += 1;
        if matches!(status, Status::Unavailable) {
            continue;
        }
        let key = (catalog, group);
        if applicable.insert(key.clone()) {
            totals.applicable += 1;
        }
        match status {
            Status::Applied if applied.insert(key) => totals.matched += 1,
            Status::Failed => totals.errors += 1,
            Status::Pending if default => totals.recommended += 1,
            _ => {}
        }
    }
    counts
}
fn inspect_available(t: &Value, os: u32) -> Result<(usize, Vec<Entry>)> {
    if eligible(t, os)? {
        inspect_tweak(t, None)
    } else {
        Ok((0, Vec::new()))
    }
}

fn inspect_row(t: &Value, os: u32) -> crate::tweak_report::Row {
    use crate::tweak_report::Row;
    match inspect_available(t, os) {
        Ok((total, changes)) => Row {
            total,
            applied: total - changes.len(),
            admin: changes.iter().any(|entry| needs_admin(&entry.action)),
            error: None,
        },
        Err(error) => Row {
            total: 0,
            applied: 0,
            admin: false,
            error: Some(error),
        },
    }
}
fn audit_json(args: &[String]) -> Result<()> {
    let (os, _) = build()?;
    let args: Vec<_> = args.iter().filter(|s| *s != "--json").cloned().collect();
    let mut report = crate::tweak_report::Audit::new();
    for t in catalog::load(&args)? {
        report.insert(field(&t, "id").into(), inspect_row(&t, os));
    }
    serde_json::to_writer(std::io::stdout().lock(), &report).map_err(err)
}

pub(crate) fn overview() -> Result<()> {
    let (os, _) = build()?;
    let tweaks = catalog::load(&[])?;
    let counts = summarize(tweaks.iter().map(|t| {
        let row = inspect_row(t, os);
        let status = if row.error.is_some() {
            Status::Failed
        } else if !row.available() {
            Status::Unavailable
        } else if row.pending() {
            Status::Pending
        } else {
            Status::Applied
        };
        (
            field(t, "catalogId").into(),
            t["exclusiveGroup"]
                .as_str()
                .unwrap_or_else(|| field(t, "id"))
                .into(),
            status,
            t["default"] == true,
        )
    }));
    let data = crate::overview::OverviewData {
        disk: crate::system::disk_space()
            .ok()
            .filter(|(free, total)| free <= total),
        logical_processors: std::thread::available_parallelism().ok().map(usize::from),
        catalogs: counts,
    };
    serde_json::to_writer(std::io::stdout().lock(), &data).map_err(err)
}
#[test]
fn overview_groups_alternatives_and_keeps_failures_visible() {
    use Status::*;
    let rows = [
        ("a", "theme", Applied, false),
        ("a", "theme", Pending, true),
        ("b", "theme", Failed, true),
        ("b", "other", Unavailable, true),
        ("c", "battery", Unavailable, false),
    ];
    let counts = summarize(rows.map(|(c, g, s, d)| (c.into(), g.into(), s, d)));
    assert_eq!(
        (
            counts["a"].tweaks,
            counts["a"].applicable,
            counts["a"].matched,
            counts["a"].recommended
        ),
        (2, 1, 1, 1)
    );
    assert_eq!(
        (
            counts["b"].applicable,
            counts["b"].errors,
            counts["b"].recommended
        ),
        (1, 1, 0)
    );
    assert_eq!(counts["c"].applicable, 0);
}
fn allowed_suggestion(risk: &str, admin: bool, elevated: bool) -> bool {
    matches!(risk, "safe" | "moderate") && (!admin || elevated)
}
pub(crate) fn suggestions(tweaks: &[Value], report: &mut crate::advice::Advice) -> Result<()> {
    let (os, _) = build()?;
    let privileged = elevated();
    for t in tweaks {
        let audit = inspect_available(t, os);
        match audit {
            Err(_) => report.failed += 1,
            Ok((0, _)) => report.unsupported += 1,
            Ok((_, changes)) if changes.is_empty() => report.active += 1,
            Ok((_, changes)) => {
                let admin = changes.iter().any(|entry| needs_admin(&entry.action));
                let risk = field(t, "risk");
                if !allowed_suggestion(risk, admin, privileged) {
                    report.skipped += 1;
                    if allowed_suggestion(risk, false, true) {
                        report.skipped_admin += 1;
                    } else {
                        report.skipped_risk += 1;
                    }
                    continue;
                }
                report.pending.push(crate::advice::Suggestion {
                    id: field(t, "id").into(),
                    title: field(t, "title").into(),
                    description: field(t, "description").into(),
                    caution: field(t, "breaks").into(),
                    moderate: risk == "moderate",
                    admin,
                });
            }
        }
    }
    report.pending.sort_by_key(|r| r.moderate);
    Ok(())
}
#[test]
fn recommendations_require_known_risk_and_sufficient_privileges() {
    assert!(!allowed_suggestion("advanced", false, true));
    assert!(!allowed_suggestion("", false, true));
    assert!(!allowed_suggestion("safe", true, false));
    assert!(allowed_suggestion("moderate", true, true));
    assert!(allowed_suggestion("safe", false, false));
}

fn validate_before(a: &Value, b: &Value) -> Result<()> {
    if b.as_object().is_none_or(|v| v.is_empty()) {
        return Err("Önceki durum eksik".into());
    }
    match field(a, "type") {
        "registry" | "gpuPreference" => match b["exists"].as_bool() {
            Some(true) => {
                encode(b)?;
            }
            Some(false) => {}
            None => return Err("Önceki kayıt defteri değeri eksik".into()),
        },
        "dnsServers" => {
            for key in ["staticV4", "staticV6"] {
                let s = b[key].as_str().ok_or("DNS yedeği eksik")?;
                if s.is_empty() {
                    continue;
                }
                let ips: Vec<_> = s.split([',', ';', ' ']).filter(|v| !v.is_empty()).collect();
                if ips.is_empty()
                    || !ips.iter().all(|v| {
                        v.parse::<std::net::IpAddr>()
                            .is_ok_and(|ip| ip.is_ipv4() == (key == "staticV4"))
                    })
                {
                    return Err("Geçersiz DNS yedeği".into());
                }
            }
        }
        "powerSetting" if a["resolvedPlan"] != b["scheme"] || !b["scheme"].is_string() => {
            return Err("Güç planı uyuşmuyor".into());
        }
        "startupEntry" => crate::startup::validate_before(a, b)?,
        "scheduledTask" if !b["enabled"].is_boolean() => return Err("Görev yedeği eksik".into()),
        "netAdapterProperty"
            if !b["existed"].is_boolean() || (b["existed"] == true && !b["value"].is_string()) =>
        {
            return Err("Ağ kartı yedeği eksik".into());
        }
        "service"
            if !matches!(
                field(b, "startup"),
                "automatic" | "automaticDelayed" | "manual" | "disabled"
            ) =>
        {
            return Err("Servis yedeği eksik".into());
        }
        "dohServer"
            if !b["exists"].is_boolean()
                || (b["exists"] == true
                    && (!b["template"].is_string()
                        || !b["autoUpgrade"].is_boolean()
                        || !b["fallback"].is_boolean())) =>
        {
            return Err("DoH yedeği eksik".into());
        }
        _ => {}
    }
    Ok(())
}

fn same_servers(x: &Value, y: &Value) -> bool {
    let (Some(x), Some(y)) = (x.as_str(), y.as_str()) else {
        return false;
    };
    x.split([',', ';', ' '])
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .eq(y
            .split([',', ';', ' '])
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase))
}

fn restored(a: &Value, current: &Value, before: &Value) -> bool {
    match field(a, "type") {
        "registry" | "gpuPreference" if before["exists"] == false => current["exists"] == false,
        "service" => before["startup"].is_string() && before["startup"] == current["startup"],
        "dnsServers" => ["staticV4", "staticV6"]
            .iter()
            .all(|k| same_servers(&before[*k], &current[*k])),
        _ => current == before,
    }
}

// C# GPU journals store the selected mode but not the full registry string.
// Reconstruct exactly what that handler wrote so unrelated later edits block undo.
fn gpu_target(a: &Value, b: &Value) -> Result<Value> {
    if !catalog::valid_action(a) || (b["exists"] == true && b["kind"] != "String") {
        return Err("Geçersiz GPU tercihi".into());
    }
    let mut value = String::new();
    for s in field(b, "value").split(';').filter(|s| !s.is_empty()) {
        if !s
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("gpupreference=")
        {
            value.push_str(s);
            value.push(';');
        }
    }
    value.push_str(&format!("GpuPreference={};", a["mode"]));
    Ok(
        json!({"type":"registry","path":r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences","name":a["exe"],"kind":"String","value":value}),
    )
}

// netsh sets the first address, then appends the rest. An interrupted
// write can leave either family unchanged or at a prefix of the target.
fn partial_dns(a: &Value, before: &Value, current: &Value) -> Result<bool> {
    let mut changed = false;
    for (key, old, v6) in [("ipv4", "staticV4", false), ("ipv6", "staticV6", true)] {
        let actual = actions::servers(&current[old], v6)?;
        if actual == actions::servers(&before[old], v6)? {
            continue;
        }
        if actual.is_empty()
            || !a[key].is_array()
            || !actions::servers(&a[key], v6)?.starts_with(&actual)
        {
            return Ok(false);
        }
        changed = true;
    }
    Ok(changed)
}

fn undo_target(e: &Entry) -> Result<Option<(Value, Value)>> {
    let a = &e.action;
    validate_before(a, &e.before)?;
    let gpu;
    let a = if a["type"] == "gpuPreference" {
        gpu = gpu_target(a, &e.before)?;
        &gpu
    } else {
        a
    };
    let (applied, current) = detect(a)?;
    if restored(a, &current, &e.before) {
        return Ok(None);
    }
    let partial = !applied
        && !e.verified
        && a["type"] == "dnsServers"
        && partial_dns(a, &e.before, &current)?;
    if (!applied && !partial)
        || (a["type"] == "dnsServers"
            && a["ipv6"].as_array().is_none_or(Vec::is_empty)
            && !same_servers(&current["staticV6"], &e.before["staticV6"]))
    {
        return Err("Değer sonradan değişti, üzerine yazılmadı".into());
    }
    Ok(Some((a.clone(), current)))
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
enum UndoState {
    Restored,
    Admin,
    Ready([u8; 32]),
    Conflict,
}

fn ready_state(current: &Value) -> Result<UndoState> {
    use sha2::{Digest, Sha256};
    Ok(UndoState::Ready(
        Sha256::digest(serde_json::to_vec(current).map_err(err)?).into(),
    ))
}

fn undo(e: &Entry, reviewed: Option<UndoState>) -> Result<bool> {
    match reviewed {
        Some(UndoState::Admin) => return Err("Yönetici izni gerekiyor".into()),
        Some(UndoState::Conflict) => return Err("Önizlemede engellenen adım atlandı".into()),
        _ => {}
    }
    let Some((a, current)) = undo_target(e)? else {
        return Ok(false);
    };
    if let Some(state) = reviewed
        && state != ready_state(&current)?
    {
        return Err("Değer önizlemeden sonra değişti".into());
    }
    if a["type"] == "dnsServers" {
        actions::write_dns(&a, Some(&e.before), Some(&current))?;
    } else {
        write(&a, Some(&e.before))?;
    }
    if !restored(&a, &detect(&a)?.1, &e.before) {
        return Err("Geri alma doğrulanamadı".into());
    }
    Ok(true)
}

fn refresh(kinds: &HashSet<String>, restart: bool, adapters: Restarts) {
    adapters.finish();
    refresh_settings(kinds, restart);
}

pub(crate) fn refresh_settings(kinds: &HashSet<String>, restart: bool) {
    if kinds
        .iter()
        .any(|k| matches!(k.as_str(), "broadcast" | "explorer" | "signout" | "mouse"))
    {
        crate::shell_refresh::notify();
    }
    if kinds.contains("mouse")
        && let Err(e) = crate::shell_refresh::mouse()
    {
        eprintln!("Fare ayarı oturuma aktarılamadı. {e} Oturumu kapatıp açın.");
    }
    if kinds.contains("explorer")
        && restart
        && let Err(e) = crate::explorer::restart()
    {
        eprintln!("Gezgin yeniden başlatılamadı: {e}");
    }
    if kinds.contains("reboot") {
        println!("Bazı değişikliklerin etkinleşmesi için bilgisayarı yeniden başlatın.");
    }
    if kinds.contains("signout") || (kinds.contains("explorer") && !restart) {
        println!("Bazı değişikliklerin etkinleşmesi için oturumu kapatıp açın.");
    }
}

fn digest(j: &Journal) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(j).map_err(err)?)
    ))
}

fn report(dir: &Path, files: Vec<PathBuf>) -> Result<()> {
    use crate::journal_report::{Group, Item, Report};
    use std::collections::HashMap;
    let mut report = Report {
        directory: dir.display().to_string(),
        ..Default::default()
    };
    let titles: HashMap<_, _> = catalog::load(&[])
        .unwrap_or_default()
        .into_iter()
        .map(|v| (field(&v, "id").to_owned(), field(&v, "title").to_owned()))
        .collect();
    for path in files {
        let j = match read(&path) {
            Ok(j) => j,
            Err(e) => {
                report.errors.push(format!("{} • {e}", path.display()));
                continue;
            }
        };
        let mut groups = Vec::<Group>::new();
        let mut indices = HashMap::new();
        for e in &j.entries {
            let idx = *indices.entry(&e.tweak_id).or_insert_with(|| {
                groups.push(Group {
                    id: e.tweak_id.clone(),
                    title: titles.get(&e.tweak_id).unwrap_or(&e.label).clone(),
                    count: 0,
                });
                groups.len() - 1
            });
            groups[idx].count += 1;
        }
        report.items.push(Item {
            path: path.display().to_string(),
            digest: digest(&j)?,
            created: j.created_at,
            label: j.label,
            build: j.windows_build,
            count: j.entries.len(),
            completed: j.reverted_entries.len(),
            unverified: j.entries.iter().filter(|e| !e.verified).count(),
            admin: j.entries.iter().any(|e| needs_admin(&e.action)),
            groups,
        });
    }
    println!("{}", serde_json::to_string(&report).map_err(err)?);
    Ok(())
}

fn undo_review(j: &Journal) -> Result<(String, String, Vec<UndoState>)> {
    use sha2::{Digest, Sha256};
    let admin = elevated();
    let mut states = Vec::new();
    let mut adapters = Restarts::default();
    let mut lines = Vec::new();
    let (mut ready, mut restored, mut blocked) = (0, 0, 0);
    for e in j.entries.iter().rev() {
        let (state, reason) = match undo_target(e) {
            Ok(None) => {
                restored += 1;
                (UndoState::Restored, "Zaten eski değerinde".to_string())
            }
            Ok(Some(_)) if !admin && needs_admin(&e.action) => {
                blocked += 1;
                (UndoState::Admin, "Yönetici izni gerekiyor".into())
            }
            Ok(Some((_, current))) => {
                ready += 1;
                adapters.include(&e.action);
                (ready_state(&current)?, "Geri alınabilir".into())
            }
            Err(error) => {
                blocked += 1;
                (UndoState::Conflict, error)
            }
        };
        states.push(state);
        let note = if e.verified {
            ""
        } else {
            " • İlk uygulama doğrulanamadı"
        };
        lines.push(format!(
            "• {} — {reason}{note}",
            e.label.replace(['\r', '\n'], " ")
        ));
    }
    if let Some(warning) = adapters.warning() {
        lines.insert(0, warning);
    }
    let token = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(digest(j)?, &states)).map_err(err)?)
    );
    Ok((
        token,
        format!(
            "{ready} geri alınabilir  •  {restored} zaten eski değerinde  •  {blocked} engelli\n{}",
            lines.join("\n")
        ),
        states,
    ))
}

fn revert(
    path: &Path,
    yes: bool,
    dry: bool,
    restart: bool,
    expected: Option<&str>,
    snapshot: Option<&str>,
) -> Result<()> {
    let mut j = read(path)?;
    if let Some(key) = expected
        && digest(&j)? != key
    {
        return Err("Kayıt önizlemeden sonra değişti. Listeyi yenileyin.".into());
    }
    println!(
        "{} • {} • {} değişiklik",
        path.display(),
        j.created_at,
        j.entries.len()
    );
    if snapshot.is_none() {
        let mut adapters = Restarts::default();
        for e in &j.entries {
            adapters.include(&e.action);
            println!("  {} • {} • {}", e.tweak_id, e.label, e.action);
        }
        if let Some(warning) = adapters.warning() {
            println!("{warning}");
        }
    }
    if dry && snapshot.is_none() {
        return Ok(());
    }
    if j.entries.iter().any(|e| !needs_admin(&e.action))
        && !j
            .user
            .eq_ignore_ascii_case(&env::var("USERNAME").map_err(err)?)
    {
        return Err("Kullanıcı ayarları yalnızca kaydı oluşturan hesapta geri alınabilir.".into());
    }
    if snapshot == Some("new") {
        if !dry || yes {
            return Err("Yeni özet yalnızca önizlemede alınabilir.".into());
        }
        let (key, summary, _) = undo_review(&j)?;
        println!("Önizleme özeti • {key}\n{summary}");
        return Ok(());
    }
    if dry {
        return Err("Önizleme için --snapshot new kullanın.".into());
    }
    confirm(yes)?;
    let _guard = lock(path.parent().ok_or("Dosya yolu eksik")?)?;
    let current = read(path)?;
    if serde_json::to_value(&current).map_err(err)? != serde_json::to_value(&j).map_err(err)? {
        return Err("Kayıt değişti. Yeniden deneyin.".into());
    }
    let reviewed = if let Some(token) = snapshot {
        let (actual, _, states) = undo_review(&j)?;
        if !actual.eq_ignore_ascii_case(token) {
            return Err("Ayar durumu önizlemeden sonra değişti. Tekrar inceleyin.".into());
        }
        Some(states)
    } else {
        None
    };
    let mut kinds = HashSet::new();
    let mut adapters = Restarts::default();
    for (pos, i) in (0..j.entries.len()).rev().enumerate() {
        let changed = match undo(&j.entries[i], reviewed.as_ref().map(|s| s[pos])) {
            Ok(changed) => changed,
            Err(e) => {
                eprintln!(
                    "HATA {} • {}: {e}",
                    j.entries[i].tweak_id, j.entries[i].label
                );
                continue;
            }
        };
        let entry = j.entries.remove(i);
        println!("GERİ ALINDI {} • {}", entry.tweak_id, entry.label);
        if changed {
            adapters.include(&entry.action);
            kinds.insert(entry.refresh.clone());
        }
        j.reverted_entries.push(entry);
        save(path, &j)?;
    }
    refresh(&kinds, restart, adapters);
    if !j.entries.is_empty() {
        return Err("Geri alınamayan değişiklikler kayıtta korundu".into());
    }
    let mut archive = path.with_extension("json.reverted");
    if archive.try_exists().map_err(err)? {
        archive = path.with_extension(format!("json.{}.reverted", unique()));
    }
    fs::rename(path, archive).map_err(err)
}

fn apply(
    mut j: Journal,
    changes: Vec<Entry>,
    dir: &Path,
    yes: bool,
    restore: bool,
    restart: bool,
) -> Result<()> {
    let admin = elevated();
    if !admin && changes.iter().any(|e| needs_admin(&e.action)) {
        return Err("Yönetici yetkisi gerekiyor".into());
    }
    confirm(yes)?;
    let _guard = lock(dir)?;
    if admin && restore {
        crate::recovery::create()
            .map_err(|e| format!("Geri yükleme noktası oluşturulamadı: {e}"))?;
    }
    let path = dir.join(format!("{}-{}.json", j.label, unique()));
    let mut kinds = HashSet::new();
    println!("Geri alma kaydı: {}", path.display());
    let mut created = HashSet::new();
    let mut adapters = Restarts::default();
    for mut e in changes {
        let (done, current) = detect(&e.action)?;
        if done {
            continue;
        }
        let same_batch_key = e.action["type"] == "registry"
            && e.before == json!({"exists":false,"keyExisted":false})
            && current == json!({"exists":false,"keyExisted":true})
            && created.contains(&field(&e.action, "path").to_ascii_lowercase());
        if current != e.before && !same_batch_key {
            return Err(format!("{} değişti. Yeniden denetleyin.", e.tweak_id));
        }
        e.applied_at = now();
        j.entries.push(e);
        save(&path, &j)?;
        let entry = j.entries.last_mut().ok_or("Boş işlem kaydı")?;
        if write_tracked(&entry.action, None)? {
            created.insert(field(&entry.action, "path").to_ascii_lowercase());
        }
        entry.verified = detect(&entry.action)?.0;
        if !entry.verified {
            return Err(format!(
                "{} doğrulanamadı, geri alma kaydı korundu",
                entry.tweak_id
            ));
        }
        kinds.insert(entry.refresh.clone());
        adapters.include(&entry.action);
        println!("UYGULANDI {}", entry.tweak_id);
        save(&path, &j)?;
    }
    refresh(&kinds, restart, adapters);
    Ok(())
}

pub(crate) fn startup_change(
    tweaks: Vec<Value>,
    yes: bool,
    dry: bool,
    dir: Option<PathBuf>,
) -> Result<()> {
    let dir = match dir {
        Some(d) => d,
        None => PathBuf::from(env::var_os("ProgramData").ok_or("ProgramData eksik")?)
            .join(r"WinOpt\journals"),
    };
    plan(&[], Some(tweaks), true, &dir, yes, dry, false)
}

// Capture the resolved targets and their values, excluding volatile timestamps.
fn plan_digest(tweaks: &[Value], changes: &[Entry], plan: Option<&str>) -> Result<String> {
    use sha2::{Digest, Sha256};
    let states: Vec<_> = changes
        .iter()
        .map(|e| (&e.tweak_id, &e.key, &e.action, &e.before))
        .collect();
    let bytes = serde_json::to_vec(&(tweaks, states, plan)).map_err(err)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

// Internal read-only profile review uses the same targets and digest as apply.
pub(crate) fn review_profile(tweaks: Vec<Value>) -> Result<()> {
    let args = ["--details", "--review", "--snapshot", "new"].map(String::from);
    plan(
        &args,
        Some(tweaks),
        true,
        Path::new("."),
        false,
        true,
        false,
    )
}
fn review_ready(empty: bool, needs_elevation: bool) -> Result<()> {
    if empty {
        return Err(
            "Uygulanacak değişiklik yok. Ayarlar zaten etkin veya sistemle uyumsuz.".into(),
        );
    }
    if needs_elevation {
        return Err("Seçilen ayarlar için yönetici olarak yeniden başlatın veya yönetici gerektirenleri kaldırın.".into());
    }
    Ok(())
}
#[test]
fn empty_or_unprivileged_profile_is_not_confirmable() {
    assert!(review_ready(true, false).is_err());
    assert!(review_ready(false, true).is_err());
    assert!(review_ready(false, false).is_ok());
}
fn plan(
    args: &[String],
    selection: Option<Vec<Value>>,
    applying: bool,
    dir: &Path,
    yes: bool,
    dry: bool,
    restart: bool,
) -> Result<()> {
    let tweaks = match selection {
        Some(items) => items,
        None if applying => catalog::load_for_apply(args)?,
        None => catalog::load(args)?,
    };
    let has = |kind: &str| {
        tweaks.iter().any(|t| {
            t["actions"]
                .as_array()
                .is_some_and(|items| items.iter().any(|a| a["type"] == kind))
        })
    };
    if applying && has("powerPlan") && has("powerSetting") {
        return Err("Güç planı ve ayarları ayrı uygulanmalı".into());
    }
    let scheme = if applying && (has("powerPlan") || has("powerSetting")) {
        Some(actions::active()?)
    } else {
        None
    };
    let (os, windows_build) = build()?;
    println!("Windows {windows_build} • {} ayar", tweaks.len());
    let mut changes = Vec::new();
    let mut issues = 0;
    let details = args.iter().any(|s| s == "--details");
    let review = dry && args.iter().any(|s| s == "--review");
    for t in &tweaks {
        if review {
            let risk = match field(t, "risk") {
                "safe" => "Düşük",
                "moderate" => "Orta",
                _ => "Yüksek",
            };
            println!(
                "\n{}  •  {risk} risk\n{}",
                field(t, "title"),
                field(t, "description")
            );
            if let Some(note) = t["breaks"].as_str() {
                println!("{note}");
            }
        }
        let id = field(t, "id");
        if t["exclusiveGroup"] == "gaming.gpu" && applying {
            println!("{} • {}", field(t, "title"), field(t, "description"));
            if let Some(warning) = t["breaks"].as_str().filter(|s| !s.is_empty()) {
                println!("{warning}");
            }
        }
        if !eligible(t, os)? {
            println!("YOK     {id} • koşul sağlanmadı");
            continue;
        }
        match plan_tweak(t, details) {
            Ok(items) => {
                if review && items.iter().any(|item| needs_admin(&item.action)) {
                    println!("Yönetici yetkisi gerekli.");
                }
                if review && !items.is_empty() {
                    println!("Planlanan ayar • {}", field(t, "title"));
                    match field(t, "refresh") {
                        "reboot" => println!("Etkinleşmesi için bilgisayarı yeniden başlatın."),
                        "signout" => println!("Etkinleşmesi için oturumu kapatıp açın."),
                        "explorer" => println!(
                            "Gezgin’in yeniden başlaması veya oturumun yenilenmesi gerekir."
                        ),
                        _ => {}
                    }
                }
                changes.extend(items)
            }
            Err(e) => {
                issues += 1;
                eprintln!("HATA    {id} • {e}");
            }
        }
    }
    if applying {
        let mut adapters = Restarts::default();
        for entry in &changes {
            adapters.include(&entry.action);
        }
        if let Some(warning) = adapters.warning() {
            println!("{warning}");
        }
        for e in &changes {
            if e.action.get("gpuMode").is_some() {
                println!("DEĞİŞECEK {} • {}", e.tweak_id, field(&e.action, "name"));
            } else {
                println!("DEĞİŞECEK {} • {} • {}", e.tweak_id, e.label, e.action);
            }
        }
    }
    println!("{} değişiklik • {issues} hata", changes.len());
    if issues > 0 && applying {
        return Err("Eksik önizleme, işlem yapılmadı".into());
    }
    if review {
        review_ready(
            changes.is_empty(),
            !elevated() && changes.iter().any(|e| needs_admin(&e.action)),
        )?;
    }
    if let Some(id) = &scheme
        && (actions::active()? != *id
            || changes.iter().any(|e| {
                e.action["type"] == "powerSetting"
                    && e.action["resolvedPlan"].as_str() != Some(id.as_str())
            }))
    {
        return Err("Etkin güç planı değişti. Yeniden denetleyin.".into());
    }
    if let Some(pair) = args.windows(2).find(|a| a[0] == "--snapshot") {
        let hash = plan_digest(&tweaks, &changes, scheme.as_deref())?;
        if pair[1] == "new" && dry {
            println!("Önizleme özeti • {hash}");
        } else if pair[1] != hash {
            return Err(
                "Önizlemeden sonra hedefler veya ayarlar değişti. Yeniden inceleyin.".into(),
            );
        }
    }
    if !applying || dry || changes.is_empty() {
        return Ok(());
    }
    let label = field(&tweaks[0], "catalogId");
    let label = if tweaks.iter().all(|t| t["catalogId"] == label)
        && label.len() <= 64
        && label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        label
    } else {
        "winopt"
    };
    let j = Journal {
        format: 1,
        created_at: now(),
        label: label.into(),
        windows_build,
        user: env::var("USERNAME").unwrap_or_default(),
        entries: vec![],
        reverted_entries: vec![],
    };
    apply(
        j,
        changes,
        dir,
        yes,
        !args.iter().any(|s| s == "--no-restore-point"),
        restart,
    )
}

pub fn run(command: &str, args: &[String]) -> Result<()> {
    let mut dir = PathBuf::from(env::var_os("ProgramData").ok_or("ProgramData eksik")?)
        .join(r"WinOpt\journals");
    let mut journal = None;
    let mut json = false;
    let mut expected = None;
    let mut snapshot = None;
    let (mut yes, mut dry, mut restart) = (false, false, false);
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--json" if matches!(command, "journals" | "audit") && !json => json = true,
            "--snapshot" if matches!(command, "apply" | "revert") && snapshot.is_none() => {
                snapshot = Some(
                    iter.next()
                        .filter(|s| {
                            *s == "new"
                                || (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        })
                        .ok_or("Geçersiz önizleme özeti")?
                        .as_str(),
                );
            }
            "--expected" if command == "revert" && expected.is_none() => {
                expected = Some(
                    iter.next()
                        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or("Geçersiz kayıt özeti")?
                        .to_ascii_lowercase(),
                );
            }
            "--yes" | "-y" => yes = true,
            "--dry-run" => dry = true,
            "--review"
                if command == "apply"
                    && args.iter().any(|a| a == "--dry-run")
                    && !args.iter().any(|a| matches!(a.as_str(), "--yes" | "-y")) => {}
            "--restart-explorer" => restart = true,
            "--details" | "--no-restore-point" if matches!(command, "audit" | "apply") => {}
            "--journal-dir" | "--journal" | "--only" | "--catalog" | "--catalog-dir"
            | "--game-exe" => {
                let s = iter
                    .next()
                    .filter(|s| !s.trim().is_empty() && !s.starts_with('-'))
                    .ok_or_else(|| format!("{flag} bir değer bekliyor"))?;
                match flag.as_str() {
                    "--journal-dir" => dir = PathBuf::from(s),
                    "--journal"
                        if matches!(command, "revert" | "journals") && journal.is_none() =>
                    {
                        journal = Some(PathBuf::from(s))
                    }
                    "--only" | "--catalog" | "--catalog-dir" | "--game-exe"
                        if matches!(command, "audit" | "apply") => {}
                    _ => return Err(format!("Geçersiz seçenek: {flag}")),
                }
            }
            _ => return Err(format!("Bilinmeyen seçenek: {flag}")),
        }
    }
    match command {
        "journals" => {
            if let Some(file) = journal {
                if !json {
                    return Err("Tek kayıt için --json kullanın.".into());
                }
                return report(file.parent().ok_or("Dosya yolu eksik")?, vec![file.clone()]);
            }
            let files = active(&dir)?;
            if json {
                return report(&dir, files);
            }
            if files.is_empty() {
                println!("Aktif kayıt yok ({})", dir.display());
            }
            for path in files {
                match read(&path) {
                    Ok(j) => println!(
                        "{} • {} değişiklik • {}",
                        j.created_at,
                        j.entries.len(),
                        path.display()
                    ),
                    Err(e) => eprintln!("{}: {e}", path.display()),
                }
            }
            Ok(())
        }
        "revert" => {
            let path = match journal {
                Some(p) => fs::canonicalize(p).map_err(err)?,
                None => active(&dir)?
                    .into_iter()
                    .next()
                    .ok_or("Geri alınacak kayıt yok")?,
            };
            revert(&path, yes, dry, restart, expected.as_deref(), snapshot)
        }
        "audit" if json => audit_json(args),
        "apply" | "audit" => plan(args, None, command == "apply", &dir, yes, dry, restart),
        _ => Err(format!("Bilinmeyen komut: {command}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_dns_accepts_only_known_steps_and_binds_the_review() {
        let action = json!({"type":"dnsServers","ipv4":["1.1.1.1","1.0.0.1"],"ipv6":["2606:4700:4700::1111","2606:4700:4700::1001"]});
        let old = json!({"staticV4":"9.9.9.9","staticV6":""});
        let first = json!({"staticV4":"1.1.1.1","staticV6":""});
        let both = json!({"staticV4":"1.1.1.1,1.0.0.1","staticV6":"2606:4700:4700:0:0:0:0:1111"});
        assert!(partial_dns(&action, &old, &first).unwrap());
        assert!(partial_dns(&action, &old, &both).unwrap());
        assert!(ready_state(&first).unwrap() != ready_state(&both).unwrap());
        for changed in [
            json!({"staticV4":"1.0.0.1","staticV6":""}),
            json!({"staticV4":"1.1.1.1,8.8.8.8","staticV6":""}),
            json!({"staticV4":"1.1.1.1","staticV6":"::1"}),
            json!({"staticV4":"","staticV6":""}),
            old.clone(),
        ] {
            assert!(!partial_dns(&action, &old, &changed).unwrap());
        }
        assert!(partial_dns(&action, &old, &json!({"staticV4":"1.1.1.1"})).is_err());
        let v4 = json!({"type":"dnsServers","ipv4":["1.1.1.1","1.0.0.1"]});
        assert!(!partial_dns(&v4, &old, &both).unwrap());
        assert!(partial_dns(&v4, &old, &first).unwrap());
    }
    #[test]
    fn approval_is_bound_to_plan_target_and_original_state() {
        let mut entries = vec![Entry {
            tweak_id: "power".into(),
            key: "k".into(),
            label: "title".into(),
            refresh: "none".into(),
            action: json!({"ac":300}),
            before: json!({"ac":600}),
            verified: false,
            applied_at: "first".into(),
        }];
        let digest = |rows: &[Entry], plan: &str| plan_digest(&[], rows, Some(plan)).unwrap();
        let first = digest(&entries, "a");
        entries[0].applied_at = "second".into();
        assert_eq!(first, digest(&entries, "a"));
        assert_ne!(first, digest(&entries, "b"));
        entries[0].before["ac"] = json!(900);
        assert_ne!(first, digest(&entries, "a"));
        entries[0].before["ac"] = json!(600);
        entries[0].action["ac"] = json!(0);
        assert_ne!(first, digest(&entries, "a"));
        assert_ne!(digest(&[], "a"), digest(&[], "b"));
    }

    #[test]
    #[ignore = "Creates a private volatile test key and temporary journal"]
    fn isolated_apply_partial_undo_and_retry() -> Result<()> {
        struct Fixture {
            key: String,
            dir: PathBuf,
        }
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&self.key);
                if let Ok(files) = fs::read_dir(&self.dir) {
                    for f in files.flatten() {
                        let _ = fs::remove_file(f.path());
                    }
                    let _ = fs::remove_dir(&self.dir);
                }
            }
        }
        let id = format!("WinOpt-Test-{}", unique());
        let dir = env::temp_dir().join(&id);
        fs::create_dir(&dir).map_err(err)?;
        let key = format!(r"Software\{id}");
        let (reg, disposition) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_options_flags(
                &key,
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS | KEY_WOW64_64KEY,
            )
            .map_err(err)?;
        assert!(matches!(disposition, REG_CREATED_NEW_KEY));
        let fixture = Fixture { key, dir };
        let path = format!(r"HKCU\{}", fixture.key);
        reg.set_value("existing", &42u32).map_err(err)?;
        let act = |name: &str| json!({"type":"registry","path":path,"name":name,"kind":"DWord","value":1});
        let changes = plan_tweak(
            &json!({"id":"test","title":"Sınama","actions":[act("existing"),act("new")]}),
            false,
        )?;
        assert_eq!(changes.len(), 2);
        let j = Journal {
            format: 1,
            created_at: now(),
            label: "test".into(),
            windows_build: "1".into(),
            user: env::var("USERNAME").map_err(err)?,
            entries: vec![],
            reverted_entries: vec![],
        };
        apply(j, changes, &fixture.dir, true, false, false)?;
        let file = active(&fixture.dir)?.pop().unwrap();
        let first = digest(&read(&file)?)?;
        let get = |name: &str| reg.get_value::<u32, _>(name).unwrap();
        assert_eq!((get("existing"), get("new")), (1, 1));
        reg.set_value("existing", &88u32).map_err(err)?;
        let (conflict, summary, _) = undo_review(&read(&file)?)?;
        assert!(summary.contains("1 engelli"));
        assert!(summary.contains("1 geri alınabilir"));
        assert_eq!((get("existing"), get("new")), (88, 1));
        reg.set_value("existing", &1u32).map_err(err)?;
        assert!(
            revert(&file, true, false, false, Some(&first), Some(&conflict))
                .unwrap_err()
                .contains("Ayar durumu")
        );
        assert_eq!(get("new"), 1);
        reg.set_value("existing", &88u32).map_err(err)?;
        assert!(revert(&file, true, false, false, Some(&first), Some(&conflict)).is_err());
        assert_eq!(get("existing"), 88);
        assert_eq!(
            reg.get_raw_value("new").unwrap_err().kind(),
            ErrorKind::NotFound
        );
        let partial = read(&file)?;
        assert_eq!(
            (partial.entries.len(), partial.reverted_entries.len()),
            (1, 1)
        );
        reg.set_value("existing", &1u32).map_err(err)?;
        assert!(
            revert(&file, true, false, false, Some(&first), None)
                .unwrap_err()
                .contains("önizlemeden")
        );
        assert_eq!(get("existing"), 1);
        let (ready, summary, _) = undo_review(&partial)?;
        assert!(summary.contains("0 engelli"));
        revert(
            &file,
            true,
            false,
            false,
            Some(&digest(&partial)?),
            Some(&ready),
        )?;
        assert_eq!(get("existing"), 42);
        assert!(active(&fixture.dir)?.is_empty());
        assert!(file.with_extension("json.reverted").is_file());
        // Exercise the production GPU action and journal on the volatile test key only.
        let exe = env::current_exe().map_err(err)?;
        let exe = exe.to_str().ok_or("Test yolu")?;
        let mut gpu = crate::games::gpu_tweaks(exe)?.pop().unwrap();
        let action = &mut gpu["actions"][0];
        let original = "AutoHDREnable=1;GpuPreference=1;Other=42;";
        let desired = "AutoHDREnable=1;Other=42;GpuPreference=2;";
        action["path"] = json!(path);
        action["observed"] = json!(original);
        action["value"] = json!(crate::games::merge(original, 2));
        reg.set_value(exe, &original).map_err(err)?;
        plan(
            &["--no-restore-point".into()],
            Some(vec![gpu]),
            true,
            &fixture.dir,
            true,
            false,
            false,
        )?;
        let gpu_file = active(&fixture.dir)?.pop().unwrap();
        let get_pref = || reg.get_value::<String, _>(exe).unwrap();
        assert_eq!(get_pref(), desired);
        reg.set_value(exe, &"Other=99;GpuPreference=2;")
            .map_err(err)?;
        assert!(revert(&gpu_file, true, false, false, None, None).is_err());
        assert_eq!(get_pref(), "Other=99;GpuPreference=2;");
        reg.set_value(exe, &desired).map_err(err)?;
        revert(&gpu_file, true, false, false, None, None)?;
        assert_eq!(get_pref(), original);
        assert!(active(&fixture.dir)?.is_empty());
        drop(reg);
        let key = fixture.key.clone();
        let dir = fixture.dir.clone();
        drop(fixture);
        assert!(!dir.exists());
        assert_eq!(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(key)
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        Ok(())
    }

    #[test]
    fn registry_round_trips_without_expanding_paths() {
        for (kind, v) in [
            ("DWord", json!(4294967295_u32)),
            ("QWord", json!(-1)),
            ("String", json!("Ölçüm")),
            ("ExpandString", json!("%SystemRoot%")),
            ("MultiString", json!(["ü", "İ"])),
            ("Binary", json!("00FEFF")),
        ] {
            let raw = encode(&json!({"kind":kind,"value":v})).unwrap();
            let before = snapshot(&raw).unwrap();
            assert_eq!(before["value"], v);
            assert_eq!(before["kind"], kind);
        }
        assert!(split(r"HKLM\{adapter.guid}").is_err());
        assert!(encode(&json!({"kind":"DWord","value":4294967296u64})).is_err());
    }

    #[test]
    fn invalid_snapshots_never_authorize_removal() {
        let a = json!({"type":"registry"});
        for b in [
            json!(null),
            json!({}),
            json!({"exists":true}),
            json!({"exists":"false"}),
        ] {
            assert!(validate_before(&a, &b).is_err());
        }
        assert!(restored(
            &a,
            &json!({"exists":false,"keyExisted":true}),
            &json!({"exists":false,"keyExisted":false})
        ));
        assert!(!restored(&a, &json!({}), &json!({"exists":false})));
        assert!(
            validate_before(
                &json!({"type":"dnsServers"}),
                &json!({"staticV4":"","staticV6":"1.1.1.1"})
            )
            .is_err()
        );
        assert!(
            validate_before(&json!({"type":"scheduledTask"}), &json!({"enabled":"true"})).is_err()
        );
        assert!(
            validate_before(
                &json!({"type":"netAdapterProperty"}),
                &json!({"existed":true})
            )
            .is_err()
        );
        assert!(restored(
            &json!({"type":"service"}),
            &json!({"startup":"manual","running":false}),
            &json!({"startup":"manual","running":true})
        ));
        assert!(same_servers(
            &json!("1.1.1.1,8.8.8.8"),
            &json!("1.1.1.1; 8.8.8.8")
        ));
        assert!(!same_servers(
            &json!("1.1.1.1,8.8.8.8"),
            &json!("8.8.8.8,1.1.1.1")
        ));
        assert!(!same_servers(&json!(""), &Value::Null));
    }

    #[test]
    fn gpu_journals_require_an_exact_match_for_non_gpu_fields() {
        let a = json!({"type":"gpuPreference","mode":2,"exe":r"C:\Games\game.exe"});
        let b = json!({"exists":true,"kind":"String","value":"ABC=1;GpuPreference=0;XYZ=2;"});
        let target = gpu_target(&a, &b).unwrap();
        assert_eq!(target["value"], "ABC=1;XYZ=2;GpuPreference=2;");
        assert_eq!(target["name"], a["exe"]);
    }

    #[test]
    fn journal_keeps_completed_entries_separate_and_replace_is_atomic() {
        let dir = env::temp_dir().join(format!("winopt-test-{}", unique()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test.json");
        let mut j:Journal=serde_json::from_value(json!({
            "format":1,"createdAt":now(),"label":"test","windowsBuild":"1","user":"test",
            "entries":[{"tweakId":"t","key":"t#0","label":"x","refresh":"none","action":{"type":"test"},
                "before":{"exists":false},"verified":false,"appliedAt":now()}]
        })).unwrap();
        save(&path, &j).unwrap();
        assert_eq!(read(&path).unwrap().entries.len(), 1);
        j.reverted_entries.push(j.entries.remove(0));
        save(&path, &j).unwrap();
        let done = read(&path).unwrap();
        assert!(done.entries.is_empty());
        assert_eq!(done.reverted_entries.len(), 1);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
