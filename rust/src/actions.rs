//! Windows actions which are not plain registry values. Journal keys match the
//! C# engine so a saved setting can be restored across the migration.
#[path = "adapter_actions.rs"]
pub(crate) mod adapter;
use serde_json::{Value, json};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{Foundation::LocalFree, System::Power::*},
    core::GUID,
};

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{key} eksik"))
}

fn guid(s: &str) -> Result<GUID, String> {
    if s.len() != 36
        || !s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
    {
        return Err("Geçersiz GUID".into());
    }
    u128::from_str_radix(&s.replace('-', ""), 16)
        .map(GUID::from_u128)
        .map_err(|e| e.to_string())
}

fn format_guid(g: GUID) -> String {
    let d = u64::from_be_bytes(g.data4);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        g.data1,
        g.data2,
        g.data3,
        d >> 48,
        d & 0xffff_ffff_ffff
    )
}

fn check(rc: u32) -> Result<(), String> {
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(rc as i32).to_string())
    }
}

pub(crate) fn active() -> Result<String, String> {
    let mut p = null_mut();
    // The API allocates the GUID with LocalAlloc on success.
    unsafe {
        check(PowerGetActiveScheme(null_mut(), &mut p))?;
        let plan = *p.as_ref().ok_or("Güç planı okunamadı")?;
        LocalFree(p.cast());
        Ok(format_guid(plan))
    }
}

pub(crate) fn active_name(id: &str) -> Result<String, String> {
    let plan = guid(id)?;
    let mut buf = [0u16; 512];
    let mut bytes = size_of_val(&buf) as u32;
    // SAFETY: the supplied buffer length is in bytes. A missing name still
    // leaves a usable scheme identifier.
    let status = unsafe {
        PowerReadFriendlyName(
            null_mut(),
            &plan,
            null_mut(),
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return Ok(id.into());
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Ok(format!("{} ({id})", String::from_utf16_lossy(&buf[..len])))
}

fn display_setting(kind: &str, n: u32) -> String {
    match (kind, n) {
        ("display" | "sleep", 0) => "Hiçbir zaman".into(),
        ("display" | "sleep", v) if v % 60 == 0 => format!("{} dk", v / 60),
        ("display" | "sleep", v) => format!("{v} sn"),
        ("cpu", v) => format!("%{v}"),
        ("aspm" | "usb" | "boost", 0) => "Kapalı".into(),
        ("usb" | "boost", 1) => "Etkin".into(),
        ("boost", 2) => "Agresif".into(),
        ("boost", 3) => "Verimli etkin".into(),
        ("boost", 4) => "Verimli ısrarlı".into(),
        ("aspm", 1) => "Orta".into(),
        ("aspm", 2) => "En yüksek".into(),
        _ => format!("Mod {n}"),
    }
}
pub(crate) fn power_settings(scheme: &str) -> Result<Vec<crate::power_report::Setting>, String> {
    let tweaks = crate::catalog::load(&["--catalog".into(), "guc".into()])?;
    let mut rows = Vec::new();
    for (kind, title) in [
        ("display", "Ekranı kapat"),
        ("sleep", "Uykuya geç"),
        ("cpu", "En yüksek işlemci durumu"),
        ("boost", "İşlemci Boost"),
        ("aspm", "PCI Express tasarrufu"),
        ("usb", "USB seçmeli askıya alma"),
    ] {
        let prefix = format!("power.{kind}.");
        let a = tweaks
            .iter()
            .find(|v| v["id"].as_str().is_some_and(|id| id.starts_with(&prefix)))
            .ok_or_else(|| format!("Eksik güç ayarı • {title}"))?;
        let a = &a["actions"][0];
        let read = |source| {
            let s = Setting {
                plan: guid(scheme)?,
                group: guid(field(a, "subgroup")?)?,
                id: guid(field(a, "setting")?)?,
                source,
                target: 0,
            };
            s.read(&s.id).map(|v| display_setting(kind, v))
        };
        rows.push(crate::power_report::Setting {
            title: title.into(),
            ac: read("ac"),
            dc: read("dc"),
        });
    }
    if active()? != scheme {
        return Err("Güç planı değişti. Yenileyin.".into());
    }
    Ok(rows)
}
fn activate(plan: &GUID) -> Result<(), String> {
    check(unsafe { PowerSetActiveScheme(null_mut(), plan) })
}

struct Setting {
    plan: GUID,
    group: GUID,
    id: GUID,
    source: &'static str,
    target: u32,
}
impl Setting {
    fn new(a: &Value, before: Option<&Value>) -> Result<Self, String> {
        let scheme = field(a, "resolvedPlan")?;
        if let Some(old) = before
            && !field(old, "scheme")?.eq_ignore_ascii_case(scheme)
        {
            return Err("Kayıttaki güç planı uyuşmuyor".into());
        }
        let source = if a.get("dc").is_some() { "dc" } else { "ac" };
        let target = before.unwrap_or(a)[source]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("Geçersiz güç değeri")?;
        let s = Self {
            plan: guid(scheme)?,
            group: guid(field(a, "subgroup")?)?,
            id: guid(field(a, "setting")?)?,
            source,
            target,
        };
        if field(a, "setting")?.eq_ignore_ascii_case("bc5038f7-23e0-4960-96da-33abaf5935ec") {
            let min = guid("893dee8e-2bef-41e0-89c6-b55d0929964c")?;
            if target > 100 || s.read(&min)? > target {
                return Err("İşlemci sınırı geçersiz".into());
            }
        }
        Ok(s)
    }
    fn read(&self, id: &GUID) -> Result<u32, String> {
        let mut v = 0;
        let read = if self.source == "dc" {
            PowerReadDCValueIndex
        } else {
            PowerReadACValueIndex
        };
        check(unsafe { read(null_mut(), &self.plan, &self.group, id, &mut v) })?;
        Ok(v)
    }
    fn set(&self, v: u32) -> Result<(), String> {
        let write = if self.source == "dc" {
            PowerWriteDCValueIndex
        } else {
            PowerWriteACValueIndex
        };
        check(unsafe { write(null_mut(), &self.plan, &self.group, &self.id, v) })
    }
    fn update(&self, restore: bool) -> Result<(), String> {
        let old = self.read(&self.id)?;
        let plan = format_guid(self.plan);
        if !restore && active()? != plan {
            return Err("Etkin güç planı değişti.".into());
        }
        self.set(self.target)?;
        let refresh = active().and_then(|id| {
            if id == plan {
                activate(&self.plan)
            } else {
                Ok(())
            }
        });
        if let Err(e) = refresh {
            self.set(old)
                .map_err(|r| format!("{e} • Geri alma başarısız: {r}"))?;
            return Err(e);
        }
        Ok(())
    }
}

fn substitute(v: &mut Value, guid: &str, name: &str) {
    match v {
        Value::String(s) => {
            *s = s
                .replace("{adapter.guid}", guid)
                .replace("{adapter.name}", name)
        }
        Value::Array(items) => items.iter_mut().for_each(|v| substitute(v, guid, name)),
        Value::Object(items) => items.values_mut().for_each(|v| substitute(v, guid, name)),
        _ => {}
    }
}

// Use the physical adapter's instance GUID, not an editable display name.

pub fn expand(a: &Value) -> Result<Vec<Value>, String> {
    let kind = field(a, "type")?;
    let mut resolved = a.clone();
    if kind == "powerSetting" {
        resolved["resolvedPlan"] = json!(active()?);
    }
    let adapters =
        matches!(kind, "netAdapterProperty" | "dnsServers") || a.get("forEach").is_some();
    let rows = if adapters {
        adapter::expand(a)?
    } else if kind == "scheduledTask" && field(a, "name").is_err() {
        crate::scheduled::expand(field(a, "path")?)?
    } else {
        return Ok(vec![resolved]);
    };

    rows.into_iter()
        .map(|row| {
            let mut item = resolved.clone();
            if adapters {
                substitute(
                    &mut item,
                    field(&row, "adapterGuid")?,
                    field(&row, "adapterName")?,
                );
            }
            let obj = item.as_object_mut().ok_or("Geçersiz işlem")?;
            obj.remove("forEach");
            obj.extend(row.as_object().ok_or("Geçersiz aygıt")?.clone());
            Ok(item)
        })
        .collect()
}

pub(crate) fn servers(v: &Value, v6: bool) -> Result<Vec<String>, String> {
    let values: Vec<&str> = match v {
        Value::String(s) => s.split([',', ';', ' ']).filter(|s| !s.is_empty()).collect(),
        Value::Array(a) => a
            .iter()
            .map(|v| v.as_str().ok_or("IP adresi eksik"))
            .collect::<Result<_, _>>()?,
        _ => return Err("DNS listesi eksik".into()),
    };
    values
        .into_iter()
        .map(|s| {
            s.parse::<std::net::IpAddr>()
                .ok()
                .filter(|ip| ip.is_ipv6() == v6)
                .map(|ip| ip.to_string())
                .ok_or_else(|| format!("Geçersiz DNS adresi: {s}"))
        })
        .collect()
}

fn validate(a: &Value) -> Result<(), String> {
    if !crate::catalog::valid_action(a) {
        return Err("Geçersiz işlem".into());
    }
    match field(a, "type")? {
        "service" if field(a, "name")?.contains(['\\', '/', '*', '?', '[', ']']) => {
            return Err("Geçersiz servis adı".into());
        }
        "netAdapterProperty" | "dnsServers" => {
            let id = field(a, "adapterGuid")?;
            guid(
                id.strip_prefix('{')
                    .and_then(|s| s.strip_suffix('}'))
                    .ok_or("Kart GUID eksik")?,
            )?;
            if a["type"] == "netAdapterProperty" {
                let path = field(a, "classKey")?.to_ascii_lowercase();
                let sub = path.strip_prefix(r"system\currentcontrolset\control\class\{4d36e972-e325-11ce-bfc1-08002be10318}\").ok_or("Kart anahtarı geçersiz")?;
                if sub.len() != 4
                    || !sub.bytes().all(|c| c.is_ascii_digit())
                    || field(a, "keyword")?.contains(['\\', '/'])
                {
                    return Err("Kart özelliği geçersiz".into());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn detect(a: &Value) -> Result<(bool, Value), String> {
    validate(a)?;
    let (before, applied) = match field(a, "type")? {
        "powerPlan" => {
            let target = guid(field(a, "scheme")?)?;
            let mut len = 0;
            let rc = unsafe {
                PowerReadFriendlyName(null_mut(), &target, null(), null(), null_mut(), &mut len)
            };
            if !matches!(rc, 0 | 234) || len == 0 {
                return Err("Güç planı yok".into());
            }
            let current = active()?;
            (json!({"scheme":current}), current == format_guid(target))
        }
        "powerSetting" => {
            let s = Setting::new(a, None)?;
            let n = s.read(&s.id)?;
            (
                json!({(s.source):n,"scheme":a["resolvedPlan"]}),
                n == s.target,
            )
        }
        "service" => {
            let v = crate::system::services::snapshot(field(a, "name")?)?;
            let applied = field(&v, "startup")? == a["startup"];
            (v, applied)
        }
        "scheduledTask" => {
            let v =
                json!({"enabled":crate::scheduled::state(field(a,"path")?,field(a,"name")?,None)?});
            let applied = !v["enabled"].as_bool().ok_or("Görev yok")?;
            (v, applied)
        }
        "tcpGlobal" => {
            let v = adapter::tcp(a)?;
            let applied = field(&v, "value")? == a["value"];
            (v, applied)
        }
        "netAdapterProperty" => {
            let mut v = adapter::property(a)?;
            let fallback = v
                .as_object_mut()
                .and_then(|v| v.remove("default"))
                .unwrap_or_default();
            let applied = if v["existed"] == true {
                &v["value"]
            } else {
                &fallback
            } == &a["value"];
            (v, applied)
        }
        "dnsServers" => {
            let v = adapter::dns(a)?;
            let mut same = true;
            for (key, old, is_v6) in [("ipv4", "staticV4", false), ("ipv6", "staticV6", true)] {
                let mut current = servers(&v[old], is_v6)?;
                if a[key].is_null() {
                    continue;
                }
                let mut desired = servers(&a[key], is_v6)?;
                current.sort();
                desired.sort();
                same &= desired.is_empty() || current == desired;
            }
            (v, same)
        }
        "dohServer" => {
            let v = adapter::doh(a)?;
            let same = v["exists"].as_bool().ok_or("DoH okunamadı")?
                && field(&v, "template")?.eq_ignore_ascii_case(field(a, "template")?)
                && v["autoUpgrade"] == a["autoUpgrade"].as_bool().unwrap_or(true)
                && v["fallback"] == a["allowFallbackToUdp"].as_bool().unwrap_or(false);
            (v, same)
        }
        k => return Err(format!("Desteklenmeyen işlem: {k}")),
    };
    Ok((applied, before))
}

fn tool(name: &str, args: &[&str]) -> Result<(), String> {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let path = PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot eksik")?)
        .join("System32")
        .join(name);
    let output = Command::new(path)
        .args(args)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{name} başarısız ({})", output.status))
    }
}

fn set_servers(index: u32, family: &str, list: &[String]) -> Result<(), String> {
    let name = format!("name={index}");
    let Some(first) = list.first() else {
        return tool(
            "netsh.exe",
            &[
                "interface",
                family,
                "set",
                "dnsservers",
                &name,
                "source=dhcp",
            ],
        );
    };
    tool(
        "netsh.exe",
        &[
            "interface",
            family,
            "set",
            "dnsservers",
            &name,
            "source=static",
            &format!("address={first}"),
            "register=primary",
            "validate=no",
        ],
    )?;
    for (i, ip) in list.iter().enumerate().skip(1) {
        tool(
            "netsh.exe",
            &[
                "interface",
                family,
                "add",
                "dnsservers",
                &name,
                &format!("address={ip}"),
                &format!("index={}", i + 1),
                "validate=no",
            ],
        )?;
    }
    Ok(())
}

pub(crate) fn write_dns(
    a: &Value,
    before: Option<&Value>,
    expected: Option<&Value>,
) -> Result<(), String> {
    validate(a)?;
    let index = adapter::index(a)?;
    let old = adapter::dns(a)?;
    if expected.is_some_and(|v| v != &old) {
        return Err("DNS ayarları değişti. Yeniden inceleyin.".into());
    }
    let mut changes = Vec::new();
    for (key, snapshot, v6) in [("ipv4", "staticV4", false), ("ipv6", "staticV6", true)] {
        if v6 && a[key].as_array().is_none_or(Vec::is_empty) {
            continue;
        }
        let desired = servers(before.map_or(&a[key], |b| &b[snapshot]), v6)?;
        let previous = servers(&old[snapshot], v6)?;
        if desired != previous {
            changes.push((key, desired, previous));
        }
    }
    for (i, (family, target, _)) in changes.iter().enumerate() {
        if let Err(e) = set_servers(index, family, target) {
            let mut errors = vec![e];
            for (family, _, previous) in changes[..=i].iter().rev() {
                if let Err(error) = set_servers(index, family, previous) {
                    errors.push(format!("DNS geri alınamadı: {error}"));
                }
            }
            return Err(errors.join(" • "));
        }
    }
    let _ = tool("ipconfig.exe", &["/flushdns"]);
    Ok(())
}

fn write_doh(a: &Value, before: Option<&Value>) -> Result<(), String> {
    let server = format!("server={}", field(a, "server")?);
    let exists = adapter::doh(a)?["exists"]
        .as_bool()
        .ok_or("DoH okunamadı")?;
    let (template, upgrade, fallback) = if let Some(old) = before {
        if !old["exists"].as_bool().ok_or("DoH durumu eksik")? {
            return if exists {
                tool("netsh.exe", &["dns", "delete", "encryption", &server])
            } else {
                Ok(())
            };
        }
        (
            field(old, "template")?,
            old["autoUpgrade"].as_bool().ok_or("DoH eksik")?,
            old["fallback"].as_bool().ok_or("DoH eksik")?,
        )
    } else {
        (
            field(a, "template")?,
            a["autoUpgrade"].as_bool().unwrap_or(true),
            a["allowFallbackToUdp"].as_bool().unwrap_or(false),
        )
    };
    if !template.starts_with("https://") || template.contains(char::is_whitespace) {
        return Err("Geçersiz DoH şablonu".into());
    }
    tool(
        "netsh.exe",
        &[
            "dns",
            if exists { "set" } else { "add" },
            "encryption",
            &server,
            &format!("dohtemplate={template}"),
            if upgrade {
                "autoupgrade=yes"
            } else {
                "autoupgrade=no"
            },
            if fallback {
                "udpfallback=yes"
            } else {
                "udpfallback=no"
            },
        ],
    )
}

pub fn write(a: &Value, before: Option<&Value>) -> Result<(), String> {
    validate(a)?;
    let source = before.unwrap_or(a);
    match field(a, "type")? {
        "powerPlan" => activate(&guid(field(source, "scheme")?)?),
        "powerSetting" => Setting::new(a, before)?.update(before.is_some()),
        "scheduledTask" => {
            let enabled = match before {
                Some(v) => v["enabled"].as_bool().ok_or("Görev durumu eksik")?,
                None => false,
            };
            if crate::scheduled::state(field(a, "path")?, field(a, "name")?, Some(enabled))?
                != enabled
            {
                return Err("Görev durumu doğrulanamadı.".into());
            }
            Ok(())
        }
        "service" => {
            let mode = match field(source, "startup")? {
                "automatic" => "auto",
                "automaticDelayed" => "delayed-auto",
                "manual" => "demand",
                "disabled" => "disabled",
                _ => return Err("Geçersiz servis modu".into()),
            };
            let name = field(a, "name")?;
            tool("sc.exe", &["config", name, "start=", mode])?;
            // Trigger-start and dependent services can reject a run-state change.
            if before.is_some() && source["running"] == true {
                let _ = tool("sc.exe", &["start", name]);
            }
            if before.is_none() && mode == "disabled" && a["stop"] != false {
                let _ = tool("sc.exe", &["stop", name]);
            }
            Ok(())
        }
        "netAdapterProperty" => {
            let mut data = a.clone();
            data["remove"] = json!(false);
            if let Some(v) = before {
                if v["existed"].as_bool().ok_or("Kart değeri eksik")? {
                    data["value"] = json!(v["value"].as_str().ok_or("Kart değeri eksik")?);
                } else {
                    data["remove"] = json!(true);
                }
            }
            adapter::set_property(&data)
        }
        "tcpGlobal" => {
            let mut check = a.clone();
            check["value"] = source["value"].clone();
            if !crate::catalog::valid_action(&check) {
                return Err("Geçersiz TCP değeri".into());
            }
            let key = if a["setting"] == "rss" {
                "rss"
            } else {
                "autotuninglevel"
            };
            tool(
                "netsh.exe",
                &[
                    "int",
                    "tcp",
                    "set",
                    "global",
                    &format!("{key}={}", field(source, "value")?),
                ],
            )
        }
        "dnsServers" => write_dns(a, before, None),
        "dohServer" => write_doh(a, before),
        k => Err(format!("Desteklenmeyen işlem: {k}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guid_round_trip() {
        let id = "bc5038f7-23e0-4960-96da-33abaf5935ec";
        assert_eq!(format_guid(guid(id).unwrap()), id);
        assert!(guid(&id.replace('-', "_")).is_err());
    }
    #[test]
    fn power_journal_must_identify_same_plan() {
        let a = json!({"resolvedPlan":"bc5038f7-23e0-4960-96da-33abaf5935ec","dc":4});
        assert!(Setting::new(&a, Some(&json!({"scheme":"different","dc":7}))).is_err());
    }
    #[test]
    fn dns_restore_requires_correct_families() {
        assert_eq!(
            servers(&json!("1.1.1.1; 8.8.8.8"), false).unwrap(),
            ["1.1.1.1", "8.8.8.8"]
        );
        assert!(servers(&json!(""), true).unwrap().is_empty());
        assert!(servers(&json!(["1.1.1.1"]), true).is_err());
        assert!(servers(&Value::Null, false).is_err());
    }
    #[test]
    fn adapter_substitution_does_not_parse_names_as_code() {
        let mut a = json!({"path":"HKLM\\{adapter.guid}","value":["{adapter.name}"]});
        substitute(&mut a, "{abc}", "WiFi $() \"");
        assert_eq!(a["path"], "HKLM\\{abc}");
        assert_eq!(a["value"][0], "WiFi $() \"");
    }
}
