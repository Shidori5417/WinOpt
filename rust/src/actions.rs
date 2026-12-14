//! Windows actions which are not plain registry values. Journal keys match the
//! C# engine so a saved setting can be restored across the migration.
use crate::engine::powershell;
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

fn active() -> Result<String, String> {
    let mut p = null_mut();
    // The API allocates the GUID with LocalAlloc on success.
    unsafe {
        check(PowerGetActiveScheme(null_mut(), &mut p))?;
        let plan = *p.as_ref().ok_or("Güç planı okunamadı")?;
        LocalFree(p.cast());
        Ok(format_guid(plan))
    }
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
const ADAPTERS: &str = r#"
$base='SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}'
$root=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($base)
$cards=[Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces()
foreach($sub in $root.GetSubKeyNames()){
    if($sub -notmatch '^\d{4}$'){continue}
    $key=$root.OpenSubKey($sub)
    if(!$key -or !($key.GetValue('Characteristics') -band 4)){continue}
    $id=$key.GetValue('NetCfgInstanceId')
    $card=$cards | Where-Object Id -eq $id | Select-Object -First 1
    if(!$card){continue}
    if(($a.type -eq 'dnsServers' -or $a.forEach -eq 'physicalAdapterUp') -and $card.OperationalStatus -ne 'Up'){continue}
    $row=@{adapterGuid=$id.ToUpperInvariant();adapterName=$card.Name}
    if($a.type -eq 'netAdapterProperty'){
        $p=$key.OpenSubKey('Ndi\Params\'+$a.keyword)
        if(!$p -or !$p.GetValue('ParamDesc')){continue}
        $enum=$p.OpenSubKey('enum')
        if($enum -and $enum.GetValueNames() -notcontains $a.value){continue}
        $row.classKey=$base+'\'+$sub
        $row.displayName=$p.GetValue('ParamDesc')
    }
    $row
}
"#;

const TASKS: &str = r#"
$svc=New-Object -ComObject Schedule.Service
$svc.Connect()
function Walk-Folder($folder){
    foreach($task in $folder.GetTasks(1)){@{name=$task.Name;path=$folder.Path.TrimEnd('\')+'\'}}
    foreach($sub in $folder.GetFolders(0)){Walk-Folder $sub}
}
Walk-Folder ($svc.GetFolder($a.path.TrimEnd('\')))
"#;

pub fn expand(a: &Value) -> Result<Vec<Value>, String> {
    let kind = field(a, "type")?;
    let mut resolved = a.clone();
    if kind == "powerSetting" {
        resolved["resolvedPlan"] = json!(active()?);
    }
    let adapters =
        matches!(kind, "netAdapterProperty" | "dnsServers") || a.get("forEach").is_some();
    let script = if adapters {
        ADAPTERS
    } else if kind == "scheduledTask" && field(a, "name").is_err() {
        TASKS
    } else {
        return Ok(vec![resolved]);
    };
    let rows = match powershell(script, a)? {
        Value::Null => vec![],
        Value::Array(rows) => rows,
        row => vec![row],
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

const SERVICE: &str = r#"
$k=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Services\'+$a.name)
if(!$k){throw 'Servis yok'}
$mode=switch($k.GetValue('Start')){
    2 {if($k.GetValue('DelayedAutostart') -eq 1){'automaticDelayed'}else{'automatic'}}
    3 {'manual'}
    4 {'disabled'}
    default {throw 'Desteklenmeyen servis'}
}
$sc=Get-Service -Name $a.name
@{startup=$mode;running=($sc.Status -eq 'Running')}
"#;
const TASK: &str = r#"
$svc=New-Object -ComObject Schedule.Service
$svc.Connect()
$task=$svc.GetFolder($a.path.TrimEnd('\')).GetTask($a.name)
"#;
const TCP: &str = r#"
if($a.setting -eq 'rss'){
    $v=(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetOffloadGlobalSetting).ReceiveSideScaling
    if($null -eq $v){throw 'RSS yok'}
    if($v -eq 1){@{value='enabled'}}else{@{value='disabled'}}
}else{
    $v=(Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_NetTCPSetting -Filter "SettingName='Internet'").AutoTuningLevelLocal
    if($null -eq $v -or $v -gt 4){throw 'TCP okunamadi'}
    @{value=@('disabled','highlyrestricted','restricted','normal','experimental')[$v]}
}
"#;
const PROPERTY: &str = r#"
$key=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey($a.classKey,$write)
if(!$key -or $key.GetValue('NetCfgInstanceId') -ne $a.adapterGuid){throw 'Kart degisti'}
$p=$key.OpenSubKey('Ndi\Params\'+$a.keyword)
if(!$p -or !$p.GetValue('ParamDesc')){throw 'Ozellik yok'}
"#;
const DNS: &str = r#"
function Read-Servers($family){
    $k=[Microsoft.Win32.Registry]::LocalMachine.OpenSubKey("SYSTEM\CurrentControlSet\Services\$family\Parameters\Interfaces\"+$a.adapterGuid)
    if(!$k){throw 'DNS anahtari yok'}
    ([string]$k.GetValue('NameServer')).Trim()
}
@{staticV4=(Read-Servers 'Tcpip');staticV6=(Read-Servers 'Tcpip6')}
"#;
const DOH: &str = r#"
$entry=Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_DnsClientDohServerAddress |
    Where-Object { [ipaddress]$_.ServerAddress -eq [ipaddress]$a.server } | Select-Object -First 1
if(!$entry){@{exists=$false}}
else{@{exists=$true;template=$entry.DohTemplate;autoUpgrade=[bool]$entry.AutoUpgrade;fallback=[bool]$entry.AllowFallbackToUdp}}
"#;

fn servers(v: &Value, v6: bool) -> Result<Vec<String>, String> {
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
            let v = powershell(SERVICE, a)?;
            let applied = field(&v, "startup")? == a["startup"];
            (v, applied)
        }
        "scheduledTask" => {
            let v = powershell(&format!("{TASK}\n@{{enabled=[bool]$task.Enabled}}"), a)?;
            let applied = !v["enabled"].as_bool().ok_or("Görev yok")?;
            (v, applied)
        }
        "tcpGlobal" => {
            let v = powershell(TCP, a)?;
            let applied = field(&v, "value")? == a["value"];
            (v, applied)
        }
        "netAdapterProperty" => {
            let mut v = powershell(
                &[
                    "$write=$false\n",
                    PROPERTY,
                    r#"
$raw=$key.GetValue($a.keyword)
@{existed=($null -ne $raw);value=$raw;default=$p.GetValue('default')}
"#,
                ]
                .concat(),
                a,
            )?;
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
            let v = powershell(DNS, a)?;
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
            let v = powershell(DOH, a)?;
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

fn write_dns(a: &Value, before: Option<&Value>) -> Result<(), String> {
    let index = powershell(
        r#"
$card=Get-NetAdapter -Physical | Where-Object { [guid]$_.InterfaceGuid -eq [guid]$a.adapterGuid }
if(!$card){throw 'Kart yok'}
[int]$card.ifIndex
"#,
        a,
    )?
    .as_u64()
    .and_then(|i| u32::try_from(i).ok())
    .filter(|i| *i > 0)
    .ok_or("Kart kimliği okunamadı")?;
    let old = powershell(DNS, a)?;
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
    let exists = powershell(DOH, a)?["exists"]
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
            let mut data = a.clone();
            data["enabled"] = json!(enabled);
            powershell(&format!("{TASK}\n$task.Enabled=$a.enabled\n$true"), &data)?;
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
            powershell(
                &[
                    "$write=$true\n",
                    PROPERTY,
                    r#"
if($a.remove){$key.DeleteValue($a.keyword,$false)}
else{
    $enum=$p.OpenSubKey('enum')
    if($enum -and $enum.GetValueNames() -notcontains $a.value){throw 'Deger desteklenmiyor'}
    $key.SetValue($a.keyword,$a.value,[Microsoft.Win32.RegistryValueKind]::String)
}
$true
"#,
                ]
                .concat(),
                &data,
            )?;
            Ok(())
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
        "dnsServers" => write_dns(a, before),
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
