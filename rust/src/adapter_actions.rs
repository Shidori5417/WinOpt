//! Preserve network journal identity across display-name changes.
use super::{field, format_guid};
use crate::{interfaces, wmi::Session};
use serde_json::{Value, json};
use std::{io::ErrorKind, net::IpAddr};
use winreg::{RegKey, enums::*};
type Result<T> = std::result::Result<T, String>;
const CLASS: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}";
const NS: &str = r"ROOT\StandardCimv2";

// Only property writes require a device restart. Resolve the instance from
// Windows at execution time, never from the journal's label or an alias.
#[derive(Default)]
pub(crate) struct Restarts(std::collections::BTreeMap<String, Value>);
impl Restarts {
    pub fn include(&mut self, action: &Value) {
        if action["type"] == "netAdapterProperty"
            && let Some(id) = action["adapterGuid"].as_str()
        {
            self.0
                .entry(id.to_ascii_lowercase())
                .or_insert_with(|| action.clone());
        }
    }
    pub fn warning(&self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let names = self
            .0
            .iter()
            .map(|(id, a)| {
                a["adapterName"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(id)
                    .replace(['\r', '\n'], " ")
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "{} ({names}). İnternet, VPN ve uzak masaüstü bağlantıları kısa süreli kesilebilir.",
            crate::tweak_report::ADAPTER_WARNING
        ))
    }
    pub fn finish(self) {
        self.finish_with(restart);
    }
    fn finish_with(self, mut run: impl FnMut(&Value) -> Result<()>) {
        for (id, a) in self.0 {
            let name = a["adapterName"].as_str().unwrap_or(&id);
            match run(&a) {
                Ok(()) => println!("Ağ kartı yeniden başlatıldı • {name}"),
                Err(e) => println!(
                    "Ağ kartı yenilenemedi • {name} • {e} Değişikliğin etkinleşmesi için bilgisayarı yeniden başlatın."
                ),
            }
        }
    }
}
fn devices() -> Result<Vec<Value>> {
    Session::open(NS)?.rows(
        "MSFT_NetAdapter",
        &[
            "InterfaceGuid",
            "PnPDeviceID",
            "Virtual",
            "Hidden",
            "InterfaceAdminStatus",
            "HardwareInterface",
        ],
        "WHERE HardwareInterface=TRUE",
    )
}
fn instance<'a>(rows: &'a [Value], id: &str) -> Result<&'a str> {
    let mut matches = rows.iter().filter(|r| {
        r["InterfaceGuid"]
            .as_str()
            .is_some_and(|s| compare_id(s, id))
    });
    let r = matches.next().ok_or("Ağ kartı bulunamadı.")?;
    if matches.next().is_some()
        || r["HardwareInterface"] != true
        || r["Virtual"] != false
        || r["Hidden"] != false
        || r["InterfaceAdminStatus"] != 1
    {
        return Err("Ağ kartı tek bir etkin fiziksel aygıtla eşleşmedi.".into());
    }
    let pnp = field(r, "PnPDeviceID")?;
    if pnp.split('\\').count() != 3
        || pnp.split('\\').any(str::is_empty)
        || !pnp.starts_with(|c: char| c.is_ascii_alphanumeric())
        || pnp.contains(['*', '?', '/', '"'])
        || pnp.chars().any(char::is_control)
        || rows
            .iter()
            .filter(|row| {
                row["PnPDeviceID"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(pnp))
            })
            .count()
            != 1
    {
        return Err("Aygıt örneği doğrulanamadı.".into());
    }
    Ok(pnp)
}
fn restart(action: &Value) -> Result<()> {
    if action["type"] != "netAdapterProperty" {
        return Err("Ağ kartı özelliği bekleniyor.".into());
    }
    super::validate(action)?;
    let id = field(action, "adapterGuid")?;
    let rows = devices()?;
    let device = instance(&rows, id)?;
    // Validate the physical class key again immediately before the native call.
    open_property(action, false)?;
    let status = crate::console::system_tool("pnputil.exe")?
        .args(["/restart-device", device])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("PnPUtil • {status}"));
    }
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(350));
        if instance(&devices()?, id).is_ok_and(|s| s.eq_ignore_ascii_case(device)) {
            return Ok(());
        }
    }
    Err("Kartın yeniden etkinleştiği doğrulanamadı.".into())
}

pub(crate) fn physical(wireless: bool) -> Result<bool> {
    let condition = if wireless {
        "WHERE HardwareInterface=TRUE AND InterfaceType=71"
    } else {
        "WHERE HardwareInterface=TRUE"
    };
    Ok(!Session::open(NS)?
        .rows("MSFT_NetAdapter", &["InterfaceGuid"], condition)?
        .is_empty())
}
fn compare_id(a: &str, b: &str) -> bool {
    a.trim_matches(['{', '}'])
        .eq_ignore_ascii_case(b.trim_matches(['{', '}']))
}
pub(super) fn index(a: &Value) -> Result<u32> {
    let id = field(a, "adapterGuid")?;
    let rows = Session::open(NS)?.rows(
        "MSFT_NetAdapter",
        &["InterfaceGuid", "InterfaceIndex"],
        "WHERE HardwareInterface=TRUE",
    )?;
    let mut matches = rows.iter().filter(|r| {
        r["InterfaceGuid"]
            .as_str()
            .is_some_and(|s| compare_id(id, s))
    });
    let index = matches
        .next()
        .and_then(|r| r["InterfaceIndex"].as_u64())
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or("Fiziksel bağdaştırıcı bulunamadı.")?;
    if matches.next().is_some() {
        return Err("Bağdaştırıcı kimliği belirsiz.".into());
    }
    Ok(index)
}
fn parameter(key: &RegKey, keyword: &str) -> Result<(RegKey, String)> {
    if keyword.is_empty() || keyword.contains(['\\', '/', '\0']) {
        return Err("Geçersiz özellik.".into());
    }
    let p = key
        .open_subkey(format!(r"Ndi\Params\{keyword}"))
        .map_err(|e| e.to_string())?;
    let name: String = p.get_value("ParamDesc").map_err(|e| e.to_string())?;
    if name.is_empty() {
        return Err("Özellik adı yok.".into());
    }
    Ok((p, name))
}
fn supported(p: &RegKey, value: &str) -> Result<bool> {
    match p.open_subkey("enum") {
        Ok(k) => {
            for item in k.enum_values() {
                if item
                    .map_err(|e| e.to_string())?
                    .0
                    .eq_ignore_ascii_case(value)
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.to_string()),
    }
}
pub(super) fn expand(a: &Value) -> Result<Vec<Value>> {
    let cards = interfaces::interfaces()?;
    let root = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(CLASS)
        .map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for sub in root.enum_keys() {
        let sub = sub.map_err(|e| e.to_string())?;
        if sub.len() != 4 || !sub.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(key) = root.open_subkey(&sub) else {
            continue;
        };
        if key.get_value::<u32, _>("Characteristics").unwrap_or(0) & 4 == 0 {
            continue;
        }
        let Ok(id) = key.get_value::<String, _>("NetCfgInstanceId") else {
            continue;
        };
        let Some(card) = cards
            .iter()
            .find(|c| compare_id(&id, &format_guid(c.InterfaceGuid)))
        else {
            continue;
        };
        if (a["type"] == "dnsServers" || a["forEach"] == "physicalAdapterUp")
            && card.OperStatus != 1
        {
            continue;
        }
        let mut row = json!({"adapterGuid":id.to_ascii_uppercase(),"adapterName":interfaces::text(&card.Alias)});
        if a["type"] == "netAdapterProperty" {
            let Ok((p, label)) = parameter(&key, field(a, "keyword")?) else {
                continue;
            };
            if !supported(&p, field(a, "value")?)? {
                continue;
            }
            row["classKey"] = json!(format!(r"{CLASS}\{sub}"));
            row["displayName"] = json!(label);
        }
        rows.push(row)
    }
    Ok(rows)
}
fn open_property(a: &Value, write: bool) -> Result<(RegKey, RegKey)> {
    let flags = if write {
        KEY_READ | KEY_SET_VALUE
    } else {
        KEY_READ
    };
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(field(a, "classKey")?, flags)
        .map_err(|e| e.to_string())?;
    let id: String = key
        .get_value("NetCfgInstanceId")
        .map_err(|e| e.to_string())?;
    if !id.eq_ignore_ascii_case(field(a, "adapterGuid")?)
        || key.get_value::<u32, _>("Characteristics").unwrap_or(0) & 4 == 0
    {
        return Err("Bağdaştırıcı değişti.".into());
    }
    let (p, _) = parameter(&key, field(a, "keyword")?)?;
    Ok((key, p))
}
fn string(key: &RegKey, name: &str) -> Result<Option<String>> {
    match key.get_value(name) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(super) fn property(a: &Value) -> Result<Value> {
    let (k, p) = open_property(a, false)?;
    let raw = string(&k, field(a, "keyword")?)?;
    Ok(json!({"existed":raw.is_some(),"value":raw,"default":string(&p,"default")?}))
}
pub(super) fn set_property(a: &Value) -> Result<()> {
    let (k, p) = open_property(a, true)?;
    let name = field(a, "keyword")?;
    if a["remove"] == true {
        return match k.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    let v = field(a, "value")?;
    if !supported(&p, v)? {
        return Err("Değer desteklenmiyor.".into());
    }
    k.set_value(name, &v).map_err(|e| e.to_string())
}
pub(super) fn dns(a: &Value) -> Result<Value> {
    let id = field(a, "adapterGuid")?;
    let read = |family: &str| -> Result<String> {
        let k = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(format!(
                r"SYSTEM\CurrentControlSet\Services\{family}\Parameters\Interfaces\{id}"
            ))
            .map_err(|e| e.to_string())?;
        Ok(string(&k, "NameServer")?
            .unwrap_or_default()
            .trim()
            .to_owned())
    };
    Ok(json!({"staticV4":read("Tcpip")?,"staticV6":read("Tcpip6")?}))
}
pub(super) fn doh(a: &Value) -> Result<Value> {
    let ip = field(a, "server")?
        .parse::<IpAddr>()
        .map_err(|_| "Geçersiz DNS adresi.")?;
    for r in Session::open(NS)?.rows(
        "MSFT_DnsClientDohServerAddress",
        &[
            "ServerAddress",
            "DohTemplate",
            "AutoUpgrade",
            "AllowFallbackToUdp",
        ],
        "",
    )? {
        if r["ServerAddress"]
            .as_str()
            .and_then(|s| s.parse::<IpAddr>().ok())
            == Some(ip)
        {
            return Ok(
                json!({"exists":true,"template":field(&r,"DohTemplate")?,"autoUpgrade":r["AutoUpgrade"].as_bool().ok_or("DoH ayarı okunamadı.")?,"fallback":r["AllowFallbackToUdp"].as_bool().ok_or("DoH geri dönüşü okunamadı.")?}),
            );
        }
    }
    Ok(json!({"exists":false}))
}
pub(super) fn tcp(a: &Value) -> Result<Value> {
    let session = Session::open(NS)?;
    let value = if a["setting"] == "rss" {
        let rows = session.rows("MSFT_NetOffloadGlobalSetting", &["ReceiveSideScaling"], "")?;
        if rows
            .first()
            .and_then(|r| r["ReceiveSideScaling"].as_u64())
            .ok_or("RSS okunamadı.")?
            == 1
        {
            "enabled"
        } else {
            "disabled"
        }
    } else {
        let rows = session.rows(
            "MSFT_NetTCPSetting",
            &["AutoTuningLevelLocal"],
            "WHERE SettingName='Internet'",
        )?;
        let i = rows
            .first()
            .and_then(|r| r["AutoTuningLevelLocal"].as_u64())
            .ok_or("TCP okunamadı.")?;
        [
            "disabled",
            "highlyrestricted",
            "restricted",
            "normal",
            "experimental",
        ]
        .get(i as usize)
        .ok_or("Bilinmeyen TCP ayarı.")?
    };
    Ok(json!({"value":value}))
}
#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "{eeeeffff-0000-4411-aaaa-bbbbccccdddd}";
    fn physical_card() -> Value {
        json!({"HardwareInterface":true,"Virtual":false,"Hidden":false,"InterfaceAdminStatus":1,
        "InterfaceGuid":ID,"PnPDeviceID":r"PCI\VEN_1234&DEV_5678\4&ABCD&0"})
    }
    #[test]
    fn rejects_ambiguous_inactive_and_nonphysical_targets() {
        let row = physical_card();
        assert_eq!(
            instance(std::slice::from_ref(&row), &ID.to_uppercase()).unwrap(),
            row["PnPDeviceID"]
        );
        assert!(instance(&[row.clone(), row.clone()], ID).is_err());
        assert!(instance(&[], ID).is_err());
        for (key, value) in [
            ("HardwareInterface", json!(false)),
            ("Virtual", json!(true)),
            ("Hidden", json!(true)),
            ("InterfaceAdminStatus", json!(2)),
            ("InterfaceGuid", json!("other")),
            ("PnPDeviceID", json!(r"PCI\*\foo")),
            ("PnPDeviceID", json!("/deviceid")),
            ("PnPDeviceID", Value::Null),
        ] {
            let mut invalid = row.clone();
            invalid[key] = value;
            assert!(instance(&[invalid], ID).is_err());
        }
        let mut other = row.clone();
        other["InterfaceGuid"] = json!("another");
        assert!(instance(&[row, other], ID).is_err());
    }
    #[test]
    fn restart_only_once_per_changed_adapter_even_if_one_fails() {
        let mut queue = Restarts::default();
        for kind in ["dnsServers", "registry", "powerSetting", "tcpGlobal"] {
            queue.include(&json!({"type":kind,"adapterGuid":ID}));
        }
        assert!(queue.warning().is_none());
        for id in [
            ID,
            &ID.to_uppercase(),
            "{abcdef12-1234-1234-1234-123456789abc}",
        ] {
            queue.include(
                &json!({"type":"netAdapterProperty","adapterGuid":id,"adapterName":"Ethernet"}),
            );
        }
        assert!(queue.warning().unwrap().contains("VPN"));
        let mut calls = Vec::new();
        queue.finish_with(|a| {
            calls.push(a["adapterGuid"].clone());
            if calls.len() == 1 {
                Err("Test".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(calls.len(), 2);
        assert_ne!(calls[0], calls[1]);
    }
    #[test]
    #[ignore = "Requires an enabled physical network adapter. Read-only."]
    fn physical_identity_is_resolvable_without_restarting() {
        let rows = devices().unwrap();
        let live = interfaces::interfaces().unwrap();
        assert!(
            live.iter()
                .any(|card| instance(&rows, &format_guid(card.InterfaceGuid)).is_ok())
        );
    }
}
