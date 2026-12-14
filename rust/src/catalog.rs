//! Shared validation for the read-only commands and the optimization engine.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    tweaks: Vec<Value>,
}

#[derive(Default)]
struct Filters {
    game_exe: Option<String>,
    dir: Option<PathBuf>,
    catalogs: Vec<String>,
    only: Vec<String>,
}

impl Filters {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut opts = Self::default();
        let mut iter = args.iter();
        while let Some(flag) = iter.next() {
            match flag.as_str() {
                "--review"
                    if args.iter().any(|a| a == "--dry-run")
                        && !args.iter().any(|a| matches!(a.as_str(), "--yes" | "-y")) =>
                {
                    continue;
                }
                "--details" | "--dry-run" | "--yes" | "-y" | "--no-restore-point"
                | "--restart-explorer" => continue,
                "--catalog-dir" | "--catalog" | "--only" | "--journal-dir" | "--snapshot"
                | "--game-exe" => {}
                _ => return Err(format!("Bilinmeyen seçenek: {flag}")),
            }
            let value = iter
                .next()
                .filter(|s| !s.starts_with('-') && !s.trim().is_empty())
                .ok_or_else(|| format!("{flag} bir değer bekliyor"))?;
            match flag.as_str() {
                "--game-exe" => {
                    if opts.game_exe.replace(value.clone()).is_some() {
                        return Err("Tek bir oyun seçin.".into());
                    }
                }
                "--catalog-dir" => opts.dir = Some(value.into()),
                "--journal-dir" | "--snapshot" => {}
                _ => {
                    let ids = if flag == "--only" {
                        &mut opts.only
                    } else {
                        &mut opts.catalogs
                    };
                    for id in value.split(',').map(str::trim) {
                        if id.is_empty() {
                            return Err(format!("{flag} boş kimlik içeriyor"));
                        }
                        let key = id.to_lowercase();
                        if !ids.contains(&key) {
                            ids.push(key);
                        }
                    }
                }
            }
        }
        Ok(opts)
    }

    fn directory(&self) -> Result<PathBuf, String> {
        if let Some(path) = &self.dir {
            return Ok(path.clone());
        }
        crate::catalog_path::directory()
    }
}

fn text<'a>(obj: &'a Value, field: &str) -> &'a str {
    obj[field].as_str().unwrap_or_default()
}

fn guid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

pub(crate) fn integer(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    let s = v.as_str()?;
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u64::from_str_radix(hex, 16).ok().map(|n| n as i64);
    }
    s.parse().ok()
}

fn registry(a: &Value) -> bool {
    let Some((hive, sub)) = text(a, "path").split_once('\\') else {
        return false;
    };
    if !matches!(
        hive.to_ascii_uppercase().as_str(),
        "HKCU"
            | "HKEY_CURRENT_USER"
            | "HKLM"
            | "HKEY_LOCAL_MACHINE"
            | "HKU"
            | "HKEY_USERS"
            | "HKCR"
            | "HKEY_CLASSES_ROOT"
    ) || sub.trim_matches('\\').is_empty()
        || !a["name"].is_string()
    {
        return false;
    }
    let v = &a["value"];
    match text(a, "kind") {
        "DWord" => integer(v).is_some_and(|i| (i32::MIN as i64..=u32::MAX as i64).contains(&i)),
        "QWord" => integer(v).is_some(),
        "String" | "ExpandString" => v.is_string(),
        "MultiString" => {
            v.is_string()
                || v.as_array()
                    .is_some_and(|items| items.iter().all(Value::is_string))
        }
        "Binary" => {
            v.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|b| integer(b).is_some_and(|i| u8::try_from(i).is_ok()))
            }) || v.as_str().is_some_and(|s| {
                let hex = s.replace([' ', ','], "");
                hex.len().is_multiple_of(2) && hex.bytes().all(|b| b.is_ascii_hexdigit())
            })
        }
        _ => false,
    }
}

pub(crate) fn valid_action(a: &Value) -> bool {
    if a.get("forEach").is_some()
        && !matches!(text(a, "forEach"), "physicalAdapter" | "physicalAdapterUp")
    {
        return false;
    }
    let field = |k| text(a, k);
    match field("type") {
        "registry" => registry(a),
        "service" => {
            !field("name").is_empty()
                && matches!(
                    field("startup"),
                    "automatic" | "automaticDelayed" | "manual" | "disabled"
                )
        }
        "scheduledTask" => field("path").starts_with('\\'),
        "powerPlan" => {
            guid(field("scheme")) && field("scheme") != "00000000-0000-0000-0000-000000000000"
        }
        "powerSetting" => {
            let setting = field("setting");
            let v = match (a.get("ac"), a.get("dc")) {
                (Some(v), None) | (None, Some(v)) => v.as_u64(),
                _ => None,
            };
            guid(field("subgroup"))
                && guid(setting)
                && v.is_some_and(|n| {
                    u32::try_from(n).is_ok()
                        && (!setting.eq_ignore_ascii_case("bc5038f7-23e0-4960-96da-33abaf5935ec")
                            || n <= 100)
                })
        }
        "netAdapterProperty" => !field("keyword").is_empty() && a["value"].is_string(),
        "tcpGlobal" => match field("setting") {
            "autotuning" => matches!(
                field("value"),
                "disabled" | "highlyrestricted" | "restricted" | "normal" | "experimental"
            ),
            "rss" => matches!(field("value"), "disabled" | "enabled"),
            _ => false,
        },
        "dnsServers" => {
            a["ipv4"].as_array().is_some_and(|ips| {
                !ips.is_empty()
                    && ips.iter().all(|v| {
                        v.as_str()
                            .is_some_and(|s| s.parse::<std::net::Ipv4Addr>().is_ok())
                    })
            }) && (a["ipv6"].is_null()
                || a["ipv6"].as_array().is_some_and(|ips| {
                    ips.iter().all(|v| {
                        v.as_str()
                            .is_some_and(|s| s.parse::<std::net::Ipv6Addr>().is_ok())
                    })
                }))
        }
        "dohServer" => {
            field("server").parse::<IpAddr>().is_ok()
                && field("template").strip_prefix("https://").is_some_and(|s| {
                    !s.split(['/', '?', '#']).next().unwrap_or("").is_empty()
                        && !s.contains(char::is_whitespace)
                })
        }
        "startupEntry" => {
            ["name", "fingerprint", "target", "expected"]
                .iter()
                .all(|k| !field(k).trim().is_empty())
                && matches!(field("source"), "user" | "folder" | "service")
        }
        "gpuPreference" => {
            Path::new(field("exe")).is_absolute()
                && field("exe").to_ascii_lowercase().ends_with(".exe")
                && matches!(a["mode"].as_u64(), Some(0..=2))
        }
        _ => false,
    }
}

fn validate(cats: &mut [Catalog]) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut groups = HashSet::new();
    let mut catalogs = HashSet::new();
    for cat in cats {
        if cat.id.trim().is_empty() || !catalogs.insert(cat.id.to_lowercase()) {
            return Err(format!("Boş veya tekrarlanan katalog: {}", cat.id));
        }
        for t in &mut cat.tweaks {
            let id = text(t, "id").to_owned();
            let label = format!("{}/{id}", cat.id);
            for key in ["id", "title", "category"] {
                if text(t, key).trim().is_empty() {
                    return Err(format!("{label}: {key} eksik"));
                }
            }
            if !ids.insert(id.to_lowercase()) {
                return Err(format!("{label}: id tekrar ediyor"));
            }
            t["catalogId"] = json!(cat.id);
            for (key, default) in [
                ("risk", json!("safe")),
                ("refresh", json!("none")),
                ("default", json!(false)),
            ] {
                if t.get(key).is_none() {
                    t[key] = default;
                }
            }
            if !matches!(text(t, "risk"), "safe" | "moderate" | "caution")
                || !matches!(
                    text(t, "refresh"),
                    "none" | "broadcast" | "explorer" | "signout" | "reboot" | "mouse" | "adapter"
                )
                || !t["default"].is_boolean()
                || (!t["minBuild"].is_null()
                    && !t["minBuild"]
                        .as_u64()
                        .is_some_and(|i| i32::try_from(i).is_ok()))
                || (!t["exclusiveGroup"].is_null() && !t["exclusiveGroup"].is_string())
            {
                return Err(format!("{label}: geçersiz ayar bilgileri"));
            }
            if !t["conditions"].is_null()
                && !t["conditions"].as_array().is_some_and(|items| {
                    items.iter().all(|v| {
                        matches!(
                            v.as_str(),
                            Some("hasWirelessAdapter" | "hasPhysicalAdapter" | "hasBattery")
                        )
                    })
                })
            {
                return Err(format!("{label}: bilinmeyen koşul"));
            }
            if let Some(group) = t["exclusiveGroup"].as_str()
                && t["default"] == true
                && !groups.insert(group.to_owned())
            {
                return Err(format!("{label}: {group} grubunda birden fazla varsayılan"));
            }
            let actions = t["actions"]
                .as_array()
                .filter(|a| !a.is_empty())
                .ok_or_else(|| format!("{label}: actions boş"))?;
            for (i, a) in actions.iter().enumerate() {
                if !valid_action(a) {
                    return Err(format!(
                        "{label} eylem {i}: geçersiz veya bilinmeyen eylem '{}'",
                        text(a, "type")
                    ));
                }
            }
        }
    }
    Ok(())
}

fn read(opts: &Filters) -> Result<Vec<Catalog>, String> {
    let dir = opts.directory()?;
    let mut files = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|item| item.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    files.retain(|p| {
        p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    });
    files.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    if files.is_empty() {
        return Err(format!("Katalog bulunamadı: {}", dir.display()));
    }
    let mut cats = Vec::new();
    for path in files {
        let data = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut cat: Catalog = serde_json::from_str(data.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("{}: JSON hatası: {e}", path.display()))?;
        if cat.id.is_empty() {
            cat.id = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        cats.push(cat);
    }
    // Always validate the entire set before filtering: IDs and defaults are global.
    validate(&mut cats)?;
    for id in &opts.catalogs {
        if !cats.iter().any(|c| c.id.to_lowercase() == *id) {
            return Err(format!("Bilinmeyen katalog: {id}"));
        }
    }
    cats.retain(|c| opts.catalogs.is_empty() || opts.catalogs.contains(&c.id.to_lowercase()));
    if let Some(exe) = &opts.game_exe {
        if opts.catalogs != ["gaming"] || opts.dir.is_some() {
            return Err("Oyun dosyasını yalnızca yerleşik gaming kataloğuyla kullanın.".into());
        }
        let cat = cats.first_mut().ok_or("Oyun kataloğu bulunamadı.")?;
        if cat.tweaks.iter().any(|t| {
            text(t, "id")
                .to_ascii_lowercase()
                .starts_with("gaming.gpu.")
        }) {
            return Err("GPU tercihi kimliği çakışıyor.".into());
        }
        cat.tweaks.splice(0..0, crate::games::gpu_tweaks(exe)?);
    }
    for id in &opts.only {
        if !cats
            .iter()
            .flat_map(|c| &c.tweaks)
            .any(|t| text(t, "id").to_lowercase() == *id)
        {
            return Err(format!("Seçilen kataloglarda bilinmeyen ayar: {id}"));
        }
    }
    if !opts.only.is_empty() {
        for cat in &mut cats {
            cat.tweaks
                .retain(|t| opts.only.contains(&text(t, "id").to_lowercase()));
        }
        cats.retain(|cat| !cat.tweaks.is_empty());
    }
    Ok(cats)
}

fn select(args: &[String], apply: bool) -> Result<Vec<Value>, String> {
    let opts = Filters::parse(args)?;
    if apply && opts.game_exe.is_some() && opts.only.is_empty() {
        return Err("Oyun dosyası için uygulanacak ayarları --only ile seçin.".into());
    }
    let mut tweaks: Vec<_> = read(&opts)?.into_iter().flat_map(|c| c.tweaks).collect();
    if !opts.only.is_empty() {
        tweaks.sort_by_cached_key(|t| {
            opts.only
                .iter()
                .position(|id| *id == text(t, "id").to_lowercase())
        });
    } else if apply {
        tweaks.retain(|t| t["default"] == true);
    }
    if apply {
        let mut seen = HashSet::new();
        for group in tweaks.iter().filter_map(|t| t["exclusiveGroup"].as_str()) {
            if !seen.insert(group) {
                return Err(format!("Çelişen seçim: {group}"));
            }
        }
    }
    Ok(tweaks)
}

pub fn load(args: &[String]) -> Result<Vec<Value>, String> {
    select(args, false)
}
pub fn load_for_apply(args: &[String]) -> Result<Vec<Value>, String> {
    select(args, true)
}

pub fn run(command: &str, args: &[String]) -> Result<(), String> {
    let cats = read(&Filters::parse(args)?)?;
    for cat in cats {
        if command == "validate" {
            let count: usize = cat
                .tweaks
                .iter()
                .filter_map(|t| t["actions"].as_array())
                .map(Vec::len)
                .sum();
            print!(
                "{}: {} ayar, {count} eylem - geçerli\r\n",
                cat.id,
                cat.tweaks.len()
            );
            continue;
        }
        print!(
            "\r\n{}  ({}, {} ayar)\r\n",
            cat.title,
            cat.id,
            cat.tweaks.len()
        );
        let mut seen = HashSet::new();
        for group in cat.tweaks.iter().map(|t| text(t, "category")) {
            if !seen.insert(group) {
                continue;
            }
            print!("  {group}\r\n");
            for t in cat.tweaks.iter().filter(|t| text(t, "category") == group) {
                let marker = if t["default"] == true { "[V]" } else { "   " };
                let risk = match text(t, "risk") {
                    "moderate" => "[O]",
                    "caution" => "[D]",
                    _ => "[G]",
                };
                print!(
                    "    {marker} {risk} {:34} {}\r\n",
                    text(t, "id"),
                    text(t, "title")
                );
                let warning = text(t, "breaks");
                if !warning.is_empty() {
                    print!("{:48}! {warning}\r\n", "");
                }
            }
        }
        print!("\r\n");
    }
    if command == "list" {
        print!(
            "[V] = varsayılan (--only verilmeden 'apply' ile uygulanır).  Risk: [G]üvenli [O]rta [D]ikkat\r\n"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(extra: &[&str]) -> Vec<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|dir| dir.join("catalogs").is_dir())
            .unwrap();
        let mut args = vec![
            "--catalog-dir".to_owned(),
            root.join("catalogs").to_string_lossy().into_owned(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        args
    }
    #[test]
    fn bundled_catalogs_and_defaults() {
        let all = load(&args(&[])).unwrap();
        assert!(all.len() >= 106);
        let defaults = load_for_apply(&args(&[])).unwrap();
        assert!(!defaults.is_empty() && defaults.len() < all.len());
        assert!(defaults.iter().all(|t| t["default"] == true));
    }
    #[test]
    fn filters_reject_empty_and_out_of_scope_selections() {
        assert!(load_for_apply(&args(&["--only", ","])).is_err());
        assert!(load(&args(&["--catalog", "missing"])).is_err());
        assert!(
            load(&args(&[
                "--catalog",
                "guc",
                "--only",
                "nic.powersaving.off"
            ]))
            .is_err()
        );
        let items = load(&args(&[
            "--catalog",
            "AG",
            "--only",
            "NIC.powersaving.off,nic.powersaving.off",
        ]))
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["catalogId"], "ag");
    }
    #[test]
    fn bad_actions_and_duplicate_ids_are_rejected() {
        assert!(!valid_action(
            &json!({"type":"powerSetting","ac":100,"dc":90})
        ));
        assert!(!valid_action(
            &json!({"type":"registry","path":"HKCU\\Test","kind":"DWord","name":"X","value":4294967296u64})
        ));
        assert!(!valid_action(
            &json!({"type":"dnsServers","ipv4":["0:0::1"]})
        ));
        assert!(!valid_action(&json!({"type":"unknown"})));
        let mut cats = read(&Filters::parse(&args(&[])).unwrap()).unwrap();
        let duplicate = cats[0].tweaks[0].clone();
        cats[1].tweaks.push(duplicate);
        assert!(validate(&mut cats).is_err());
    }
}
