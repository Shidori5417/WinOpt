//! StartupApproved records and an explicit allowlist of optional Windows services.
//! Never edit the Run command, the file itself, machine startups or unknown layouts.
use crate::{actions, engine};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind, os::windows::fs::MetadataExt, path::PathBuf};
use winreg::{RegKey, RegValue, enums::*};

type Result<T> = std::result::Result<T, String>;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
// Keep service names in their canonical form for compatibility with SHA256(name)
// in the managed startup journals.
const OPTIONAL: &[(&str, &str)] = &[
    ("Spooler", "Yazıcılar ve PDF yazdırma çalışmayabilir."),
    (
        "WSearch",
        "Dosya ve Outlook araması yavaşlayabilir veya eksik sonuç verebilir.",
    ),
    ("MapsBroker", "Çevrimdışı harita güncellemeleri durabilir."),
    ("lfsvc", "Konum kullanan uygulamalar konum alamayabilir."),
    ("PhoneSvc", "Telefon bağlantısı işlevleri etkilenebilir."),
    ("Fax", "Faks gönderme ve alma durabilir."),
    (
        "WMPNetworkSvc",
        "Medya kitaplığı ağ üzerinden paylaşılamayabilir.",
    ),
    ("icssvc", "Mobil etkin nokta kullanılamayabilir."),
    (
        "stisvc",
        "Tarayıcı ve kamera ile görüntü alma etkilenebilir.",
    ),
    ("XboxGipSvc", "Xbox aksesuarlarıyla iletişim etkilenebilir."),
    (
        "XblAuthManager",
        "Xbox oturumu ve oyunlara giriş etkilenebilir.",
    ),
    ("XblGameSave", "Oyun kayıtları bulutla eşitlenmeyebilir."),
    (
        "XboxNetApiSvc",
        "Xbox çok oyunculu bağlantıları etkilenebilir.",
    ),
    ("PrintNotify", "Yazıcı bildirimleri etkilenebilir."),
    (
        "WiaRpc",
        "Kamera veya tarayıcı olayları uygulamalara iletilemeyebilir.",
    ),
    (
        "FrameServer",
        "Kameranın birden fazla uygulamayla kullanımı etkilenebilir.",
    ),
    (
        "SensorDataService",
        "Uygulamalar sensör verilerine erişemeyebilir.",
    ),
    (
        "SensorService",
        "Ekranın otomatik döndürülmesi çalışmayabilir.",
    ),
    (
        "SensrSvc",
        "Ortam ışığına göre parlaklık ayarı etkilenebilir.",
    ),
    ("PushToInstall", "Uzaktan uygulama kurulumu etkilenebilir."),
    ("RetailDemo", "Perakende tanıtım modu etkilenebilir."),
    ("workfolderssvc", "Çalışma Klasörleri eşitlemesi durabilir."),
    ("WalletService", "Cüzdan özellikleri kullanılamayabilir."),
    (
        "BTAGService",
        "Bluetooth kulaklıkla sesli görüşmeler etkilenebilir.",
    ),
    ("PeerDistSvc", "BranchCache içerik paylaşımı etkilenebilir."),
];

pub(crate) fn optional(name: &str) -> Result<(&'static str, &'static str)> {
    OPTIONAL
        .iter()
        .copied()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .ok_or_else(|| "Bu servis yalnızca görüntülenebilir.".into())
}

fn hash(s: &str) -> String {
    format!("{:X}", Sha256::digest(s.as_bytes()))
}

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.contains('\0'))
        .ok_or_else(|| format!("Geçersiz alan: {key}"))
}

fn allowed(source: &str, mode: &str) -> bool {
    match source {
        "service" => matches!(
            mode,
            "automatic" | "automaticDelayed" | "manual" | "disabled"
        ),
        "user" | "folder" => matches!(mode, "enabled" | "disabled"),
        _ => false,
    }
}

fn encoded(mode: &str) -> Result<String> {
    let mut b = [0u8; 12];
    match mode {
        "enabled" => b[0] = 2,
        "disabled" => {
            b[0] = 3;
            // UTC FILETIME, measured in 100ns ticks since Jan 1, 1601.
            let ticks = Utc::now().timestamp_micros() * 10 + 116444736000000000;
            b[4..].copy_from_slice(&ticks.to_le_bytes());
        }
        _ => return Err("Geçersiz başlangıç modu".into()),
    }
    Ok(STANDARD.encode(b))
}

fn mode(bytes: Option<&[u8]>) -> Result<&'static str> {
    match bytes {
        None => Ok("enabled"),
        Some([2, 0, 0, 0, _, _, _, _, _, _, _, _]) => Ok("enabled"),
        Some([3, 0, 0, 0, _, _, _, _, _, _, _, _]) => Ok("disabled"),
        _ => Err("Bilinmeyen StartupApproved biçimi korundu.".into()),
    }
}

fn bytes(v: &Value) -> Result<Option<Vec<u8>>> {
    if v.is_null() {
        return Ok(None);
    }
    let s = v
        .as_str()
        .filter(|s| s.len() == 16)
        .ok_or("Geçersiz başlangıç yedeği")?;
    STANDARD.decode(s).map(Some).map_err(|e| e.to_string())
}

fn approval(source: &str) -> Result<String> {
    let suffix = match source {
        "user" => "Run",
        "folder" => "StartupFolder",
        _ => return Err("Salt okunur kaynak".into()),
    };
    Ok(format!(r"{APPROVED}\{suffix}"))
}

fn raw(path: &str, name: &str) -> Result<Option<RegValue>> {
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .and_then(|k| k.get_raw_value(name))
    {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn folder_file(name: &str) -> Result<Option<PathBuf>> {
    if name.contains(['\\', '/', ':', '\0'])
        || name.eq_ignore_ascii_case("desktop.ini")
        || name.ends_with(['.', ' '])
    {
        return Ok(None);
    }
    let path = startup_folder(false)?;
    let file = path.join(name);
    match fs::symlink_metadata(&file) {
        Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => Ok(Some(file)),
        Ok(_) => Err("Başlangıç bağlantı noktası korunuyor".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn fingerprint(source: &str, name: &str) -> Result<String> {
    match source {
        "user" => {
            let value = raw(RUN, name)?.ok_or("Run değeri bulunamadı")?;
            if !matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) || value.bytes.len() % 2 != 0 {
                return Err("Run değeri metin değil".into());
            }
            let units: Vec<_> = value
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            let text = String::from_utf16(&units).map_err(|e| e.to_string())?;
            let command = text.trim_end_matches('\0');
            if command.trim().is_empty() || command.contains('\0') {
                return Err("Geçersiz komut".into());
            }
            Ok(hash(command))
        }
        "folder" => {
            let path = folder_file(name)?.ok_or("Başlangıç dosyası bulunamadı")?;
            let m = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            // .NET DateTime ticks use Jan 1, 0001 as the epoch.
            let ticks = m
                .last_write_time()
                .checked_add(504911232000000000)
                .ok_or("Dosya zamanı geçersiz")?;
            Ok(hash(&format!("{}|{}|{ticks}", path.display(), m.len())))
        }
        "service" => {
            optional(name)?;
            Ok(hash(name))
        }
        _ => Err("Salt okunur başlangıç kaydı".into()),
    }
}

fn state(source: &str, name: &str) -> Result<Value> {
    if source == "service" {
        optional(name)?;
        let (_, v) = actions::detect(&json!({"type":"service","name":name,"startup":"manual"}))?;
        return Ok(json!({"mode":field(&v,"startup")?,"bytes":null}));
    }
    let bytes = match raw(&approval(source)?, name)? {
        Some(v) if v.vtype == REG_BINARY => Some(v.bytes),
        Some(_) => return Err("Başlangıç değeri korunuyor".into()),
        None => None,
    };
    Ok(json!({"mode":mode(bytes.as_deref())?,"bytes":bytes.map(|b|STANDARD.encode(b))}))
}

pub(crate) fn detect(a: &Value) -> Result<(bool, Value)> {
    let source = field(a, "source")?;
    let name = field(a, "name")?;
    let expected = field(a, "expected")?;
    let target = field(a, "target")?;
    if !allowed(source, expected)
        || !allowed(source, target)
        || expected == target
        || fingerprint(source, name)? != field(a, "fingerprint")?
    {
        return Err("Kayıt değişti veya düzenlenemiyor. Yeniden tarayın.".into());
    }
    let current = state(source, name)?;
    if current["mode"] != expected && current["mode"] != target {
        return Err("Başlangıç türü değişti".into());
    }
    Ok((current["mode"] == target, current))
}

pub(crate) fn validate_before(a: &Value, old: &Value) -> Result<()> {
    let source = field(a, "source")?;
    let expected = field(a, "expected")?;
    let target = field(a, "target")?;
    if !allowed(source, expected)
        || !allowed(source, target)
        || expected == target
        || old["mode"] != expected
        || old.get("bytes").is_none()
    {
        return Err("Önceki başlangıç türü geçersiz".into());
    }
    if source == "service" {
        optional(field(a, "name")?)?;
        if !old["bytes"].is_null() {
            return Err("Geçersiz servis yedeği".into());
        }
    } else if mode(bytes(&old["bytes"])?.as_deref())? != expected
        || !a["written"].is_string()
        || mode(bytes(&a["written"])?.as_deref())? != target
    {
        return Err("Başlangıç kaydı yedeği doğrulanamadı".into());
    }
    Ok(())
}

pub(crate) fn write(a: &Value, before: Option<&Value>) -> Result<()> {
    let (done, current) = detect(a)?;
    if done != before.is_some() {
        return Err("Başlangıç türü değişti. Yeniden tarayın.".into());
    }
    validate_before(a, before.unwrap_or(&current))?;
    let source = field(a, "source")?;
    let name = field(a, "name")?;
    let target = if before.is_some() {
        field(a, "expected")?
    } else {
        field(a, "target")?
    };
    if source == "service" {
        // This command changes startup mode only. It must not stop a running service.
        return actions::write(
            &json!({"type":"service","name":name,"startup":target,"stop":false}),
            None,
        );
    }
    let new_bytes = match before {
        Some(old) => {
            if current["bytes"] != a["written"] {
                return Err("Sonradan değiştirilen başlangıç kaydı korundu".into());
            }
            bytes(&old["bytes"])?
        }
        None => bytes(&a["written"])?,
    };
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey_with_flags(approval(source)?, KEY_SET_VALUE | KEY_WOW64_64KEY)
        .map_err(|e| e.to_string())?;
    match new_bytes {
        Some(bytes) => key.set_raw_value(
            name,
            &RegValue {
                vtype: REG_BINARY,
                bytes,
            },
        ),
        None => key.delete_value(name),
    }
    .map_err(|e| e.to_string())
}

pub fn editable(cmd: &str) -> Result<()> {
    if cmd == "services" {
        let key = RegKey::predef(HKEY_LOCAL_MACHINE);
        for (name, note) in OPTIONAL {
            if let Ok(k) = key.open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}"))
                && let Ok(start) = k.get_value::<u32, _>("Start")
                && matches!(start, 2..=4)
            {
                println!(
                    "{name} • {} • {note}",
                    match start {
                        2 => "Otomatik",
                        3 => "Elle",
                        _ => "Devre dışı",
                    }
                );
            }
        }
        return Ok(());
    }
    applications(&[], false, true)
}
fn startup_folder(common: bool) -> Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr::null_mut};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_CommonStartup, FOLDERID_Startup, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    };
    let id = if common {
        FOLDERID_CommonStartup
    } else {
        FOLDERID_Startup
    };
    let mut raw = null_mut();
    // SAFETY: the shell returns a NUL-terminated CoTaskMem allocation.
    // Copy it before freeing. Do not create or modify the startup directory.
    unsafe {
        let code = SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut raw);
        if code < 0 || raw.is_null() {
            CoTaskMemFree(raw.cast());
            return Err(format!("Başlangıç klasörü bulunamadı ({code})."));
        }
        let mut n = 0;
        while *raw.add(n) != 0 {
            n += 1
        }
        let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, n)));
        CoTaskMemFree(raw.cast());
        if !path.is_absolute() {
            return Err("Başlangıç klasörü bulunamadı.".into());
        }
        Ok(path)
    }
}
struct Entry {
    name: String,
    label: &'static str,
    command: String,
    status: &'static str,
    editable: bool,
}
fn approval_mode(hive: &RegKey, group: &str, name: &str) -> &'static str {
    let raw = hive
        .open_subkey_with_flags(format!(r"{APPROVED}\{group}"), KEY_READ | KEY_WOW64_64KEY)
        .and_then(|k| k.get_raw_value(name));
    match raw {
        Ok(v) if v.vtype == REG_BINARY => mode(Some(&v.bytes)).unwrap_or("unknown"),
        Err(e) if e.kind() == ErrorKind::NotFound => "enabled",
        _ => "unknown",
    }
}
fn unambiguous(items: &mut [Entry]) {
    let mut counts = std::collections::HashMap::new();
    for item in items.iter().filter(|i| i.editable) {
        *counts.entry(item.name.to_lowercase()).or_insert(0usize) += 1;
    }
    for item in items {
        item.editable &= counts.get(&item.name.to_lowercase()) == Some(&1)
            && item.status != "unknown"
            && !item.name.contains(['\n', '\r', '•'])
            && !item.name.starts_with('-')
            && item.name.trim() == item.name;
    }
}
fn entries(editable_only: bool) -> Result<Vec<Entry>> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut items = Vec::new();
    for (hive, path, group, label, local) in [
        (&user, RUN, "Run", "Bu hesap • Run", true),
        (&machine, RUN, "Run", "Tüm kullanıcılar • Run", false),
        (
            &machine,
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
            "Run32",
            "Tüm kullanıcılar • Run32",
            false,
        ),
    ] {
        if editable_only && !local {
            continue;
        }
        let key = match hive.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
            Ok(k) => k,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        for result in key.enum_values() {
            let (name, v) = result.map_err(|e| e.to_string())?;
            if name.is_empty() {
                continue;
            }
            let valid = matches!(v.vtype, REG_SZ | REG_EXPAND_SZ);
            let status = approval_mode(hive, group, &name);
            items.push(Entry {
                name,
                label,
                command: if valid {
                    v.to_string()
                } else {
                    "Bilinmeyen kayıt biçimi".into()
                },
                status,
                editable: local && valid,
            });
        }
    }
    for (common, label, hive) in [
        (false, "Bu hesap • Başlangıç klasörü", &user),
        (true, "Tüm kullanıcılar • Başlangıç klasörü", &machine),
    ] {
        if editable_only && common {
            continue;
        }
        let path = startup_folder(common)?;
        let files = match fs::read_dir(path) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        };
        for file in files {
            let file = file.map_err(|e| e.to_string())?;
            let name = file.file_name().to_string_lossy().into_owned();
            let meta = file.metadata().map_err(|e| e.to_string())?;
            if name.eq_ignore_ascii_case("desktop.ini") || meta.is_dir() {
                continue;
            }
            let status = approval_mode(hive, "StartupFolder", &name);
            items.push(Entry {
                name,
                label,
                command: file.path().display().to_string(),
                status,
                editable: !common && meta.is_file() && meta.file_attributes() & 0x400 == 0,
            });
        }
    }
    unambiguous(&mut items);
    items.sort_by_cached_key(|e| (!e.editable, e.name.to_lowercase()));
    Ok(items)
}
fn mode_label(mode: &str) -> &str {
    match mode {
        "enabled" => "Etkin",
        "disabled" => "Devre dışı",
        "manual" => "Elle",
        "automatic" => "Otomatik",
        "automaticDelayed" => "Otomatik (gecikmeli)",
        _ => "Bilinmiyor",
    }
}
pub fn report(cmd: &str) -> Result<()> {
    use crate::startup_report::Record;
    let rows = if cmd == "services" {
        crate::system::services::report()?
    } else {
        entries(false)?
            .into_iter()
            .map(|item| Record {
                title: item.name.clone(),
                name: item.name,
                group: item.label.into(),
                command: item.command,
                mode: mode_label(item.status).into(),
                editable: item.editable,
                ..Default::default()
            })
            .collect()
    };
    println!(
        "{}",
        serde_json::to_string(&rows).map_err(|e| e.to_string())?
    );
    Ok(())
}
pub(crate) fn enabled_summary() -> Result<String> {
    let active = entries(false)?
        .into_iter()
        .filter(|r| r.status == "enabled")
        .collect::<Vec<_>>();
    let mut summary = format!("Başlangıçta {} etkin kayıt", active.len());
    if !active.is_empty() {
        summary.push_str("  ·  ");
        summary.push_str(
            &active
                .iter()
                .take(3)
                .map(|r| r.name.replace(['\r', '\n'], " "))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if active.len() > 3 {
        summary.push('…');
    }
    Ok(summary)
}
pub fn applications(only: &[&str], details: bool, editable_only: bool) -> Result<()> {
    for item in entries(editable_only)? {
        if editable_only && !item.editable
            || only.iter().any(|s| !s.is_empty())
                && !only
                    .iter()
                    .any(|s| s.to_lowercase() == item.name.to_lowercase())
        {
            continue;
        }
        let state = mode_label(item.status);
        let name = item.name.replace(['\r', '\n'], " ");
        let kind = if item.editable {
            "Düzenlenebilir"
        } else {
            "Yalnızca görüntüleme"
        };
        println!("{name} • {state} • {} • {kind}", item.label);
        if details {
            println!("    {}", item.command.replace(['\r', '\n'], " "));
        }
    }
    Ok(())
}
pub fn run(cmd: &str, args: &[String]) -> Result<()> {
    let mut snapshot = None;
    let mut targets = Vec::new();
    let (mut yes, mut dry, mut dir, mut changes) = (false, false, None, Vec::new());
    let mut seen = std::collections::BTreeSet::new();
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--yes" | "-y" => yes = true,
            "--dry-run" => dry = true,
            "--snapshot" if snapshot.is_none() => {
                snapshot = Some(iter.next().ok_or("Önizleme özeti eksik.")?)
            }
            "--journal-dir" => {
                dir = Some(PathBuf::from(
                    iter.next()
                        .filter(|s| !s.starts_with('-') && !s.is_empty())
                        .ok_or("Kayıt yolu eksik")?,
                ))
            }
            _ => {
                let target = match (cmd, flag.as_str()) {
                    ("startup" | "services", "--disable") => "disabled",
                    ("startup", "--enable") => "enabled",
                    ("services", "--auto") => "automatic",
                    ("services", "--delayed-auto") => "automaticDelayed",
                    ("services", "--manual") => "manual",
                    _ => return Err(format!("Geçersiz seçenek: {flag}")),
                };
                let name = iter
                    .next()
                    .filter(|s| !s.starts_with('-') && !s.trim().is_empty() && !s.contains('\0'))
                    .ok_or("Kayıt adı gerekli")?;
                if !seen.insert(name.to_lowercase()) {
                    return Err("Aynı kayıt iki kez seçilemez.".into());
                }
                changes.push((name.as_str(), target));
            }
        }
    }
    if changes.is_empty() {
        return Err("Başlangıç türü seçin".into());
    }
    let mut tweaks = Vec::new();
    for (name, target) in changes {
        let (source, name) = if cmd == "services" {
            let (canonical, note) = optional(name)?;
            println!("{note}");
            ("service", canonical)
        } else {
            match (raw(RUN, name)?.is_some(), folder_file(name)?.is_some()) {
                (true, false) => ("user", name),
                (false, true) => ("folder", name),
                (true, true) => {
                    return Err("Aynı ad hem Run hem Başlangıç klasöründe kayıtlı".into());
                }
                _ => {
                    return Err(
                    "Düzenlenebilir kullanıcı kaydı bulunamadı. Dosya adında uzantıyı da yazın."
                        .into(),
                );
                }
            }
        };
        let fp = fingerprint(source, name)?;
        let old = state(source, name)?;
        let expected = field(&old, "mode")?;
        let path = if source == "service" {
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(format!(r"SYSTEM\CurrentControlSet\Services\{name}"))
                .and_then(|k| k.get_value::<String, _>("ImagePath"))
                .ok()
        } else {
            None
        };
        targets.push(json!([source, name, fp, old, target, path]));
        println!("{name} • {} → {}", mode_label(expected), mode_label(target));
        if target == expected {
            println!("Değişiklik gerekmiyor.");
            continue;
        }
        let mut action = json!({"type":"startupEntry","source":source,"name":name,"fingerprint":fp,"expected":expected,"target":target});
        if source != "service" {
            action["written"] = json!(encoded(target)?);
        }
        validate_before(&action, &old)?;
        let id = format!("startup.{}", hash(&format!("{source}|{name}")));
        tweaks.push(
            json!({"id":id,"catalogId":cmd,"title":name,"refresh":"none","actions":[action]}),
        );
    }
    if let Some(expected) = snapshot {
        // Bind even unchanged selections. The new StartupApproved timestamp is generated per write.
        let digest = hash(&Value::Array(targets).to_string());
        if expected == "new" && dry && !yes {
            println!("Önizleme özeti • {digest}");
        } else if !digest.eq_ignore_ascii_case(expected) {
            return Err("Önizlemeden sonra kayıt veya hedef değişti. Yeniden tarayın.".into());
        }
    }
    if tweaks.is_empty() {
        return Ok(());
    }
    engine::startup_change(tweaks, yes, dry, dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_and_unknown_startups_are_never_selectable() {
        let entry = |name: &str, status, editable| Entry {
            name: name.into(),
            label: "",
            command: String::new(),
            status,
            editable,
        };
        let mut items = [
            entry("Test", "enabled", true),
            entry("test", "disabled", true),
            entry("Other", "unknown", true),
            entry("Machine", "enabled", false),
            entry("User", "enabled", true),
        ];
        unambiguous(&mut items);
        assert_eq!(
            items.map(|i| i.editable),
            [false, false, false, false, true]
        );
    }

    #[test]
    fn protected_services_and_machine_startups_are_read_only() {
        for name in ["WinDefend", "RpcSs", "Spooler*", "Spooler\\other"] {
            assert!(optional(name).is_err());
        }
        assert_eq!(optional("wsearch").unwrap().0, "WSearch");
        assert!(!allowed("machine", "disabled"));
        assert!(!allowed("user", "manual"));
        assert!(approval("common").is_err());
    }

    #[test]
    fn startup_approved_recognizes_only_the_windows_layout() {
        assert_eq!(mode(None).unwrap(), "enabled");
        assert_eq!(encoded("enabled").unwrap(), "AgAAAAAAAAAAAAAA");
        let b = STANDARD.decode(encoded("disabled").unwrap()).unwrap();
        assert_eq!(mode(Some(&b)).unwrap(), "disabled");
        assert!(mode(Some(&[2; 12])).is_err());
        assert!(mode(Some(&[2, 0, 0, 0])).is_err());
        assert!(mode(Some(&[0; 12])).is_err());
    }

    #[test]
    fn journal_requires_previous_and_written_bytes() {
        let a = json!({"source":"user","expected":"enabled","target":"disabled","written":encoded("disabled").unwrap()});
        assert!(validate_before(&a, &json!({"mode":"enabled","bytes":null})).is_ok());
        assert!(validate_before(&a, &json!({"mode":"enabled"})).is_err());
        assert!(validate_before(&a, &json!({"mode":"enabled","bytes":a["written"]})).is_err());
        let b = json!({"source":"service","name":"WinDefend","expected":"automatic","target":"disabled"});
        assert!(validate_before(&b, &json!({"mode":"automatic","bytes":null})).is_err());
    }
}
