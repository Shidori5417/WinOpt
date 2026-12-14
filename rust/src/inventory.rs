//! Read-only hardware, driver, and battery reports shared by desktop and console.
use crate::wmi::{self, CIMV2, Session};
use serde_json::Value;
fn field(row: &Value, key: &str) -> String {
    match &row[key] {
        Value::String(v) => match v.trim() {
            "" | "Default string" | "To be filled by O.E.M." => "Bilinmiyor".into(),
            text => text.replace(['\r', '\n'], " "),
        },
        Value::Null => "Bilinmiyor".into(),
        Value::Bool(b) => {
            if *b {
                "Evet".into()
            } else {
                "Hayır".into()
            }
        }
        v => v.to_string(),
    }
}
fn date(s: &str) -> String {
    s.get(..14)
        .and_then(|raw| chrono::NaiveDateTime::parse_from_str(raw, "%Y%m%d%H%M%S").ok())
        .map(|t| t.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_else(|| s.into())
}
fn capacity(n: Option<u64>) -> String {
    n.filter(|n| *n > 0)
        .map(|n| format!("{:.2} GiB", n as f64 / 1073741824.).replace('.', ","))
        .unwrap_or_else(|| "Bilinmiyor".into())
}
pub fn hardware(json: bool) -> Result<(), String> {
    let mut items = Vec::new();
    let session = Session::open(CIMV2)?;
    let specs: [(&str, &str, &[&str], &str); 8] = [
        (
            "Windows",
            "Win32_OperatingSystem",
            &[
                "Caption",
                "Version",
                "OSArchitecture",
                "LastBootUpTime",
                "TotalVisibleMemorySize",
            ],
            "",
        ),
        (
            "İşlemci",
            "Win32_Processor",
            &["Name", "NumberOfCores", "NumberOfLogicalProcessors"],
            "",
        ),
        (
            "Ekran kartı",
            "Win32_VideoController",
            &["Name", "DriverVersion", "CurrentRefreshRate"],
            "",
        ),
        (
            "Bellek",
            "Win32_PhysicalMemory",
            &[
                "Capacity",
                "Manufacturer",
                "DeviceLocator",
                "ConfiguredClockSpeed",
            ],
            "",
        ),
        (
            "Anakart",
            "Win32_BaseBoard",
            &["Product", "Manufacturer"],
            "",
        ),
        (
            "BIOS",
            "Win32_BIOS",
            &["Manufacturer", "SMBIOSBIOSVersion"],
            "",
        ),
        (
            "Fiziksel disk",
            "Win32_DiskDrive",
            &["Model", "Size", "InterfaceType", "MediaType"],
            "",
        ),
        (
            "Ağ kartı",
            "Win32_NetworkAdapter",
            &["Name", "NetConnectionID", "NetEnabled"],
            "WHERE PhysicalAdapter=TRUE",
        ),
    ];
    let mut found = false;
    for (label, class, cols, filter) in specs {
        match session.rows(class, cols, filter) {
            Err(e) => items.push((label, vec![format!("Okunamadı • {e}")], false)),
            Ok(rows) if rows.is_empty() => items.push((label, vec!["Algılanmadı".into()], false)),
            Ok(rows) => {
                for row in rows {
                    found = true;
                    let mut parts = Vec::new();
                    for key in cols {
                        let text = field(&row, key);
                        parts.push(match *key {
                            "Capacity" | "Size" => capacity(row[key].as_u64()),
                            "TotalVisibleMemorySize" => format!(
                                "Kullanılabilir kapasite {}",
                                capacity(row[key].as_u64().and_then(|n| n.checked_mul(1024)))
                            ),
                            "LastBootUpTime" => format!("Son açılış {}", date(&text)),
                            "NumberOfCores" => format!("{text} çekirdek"),
                            "NumberOfLogicalProcessors" => format!("{text} mantıksal işlemci"),
                            "DriverVersion" => format!("Sürücü {text}"),
                            "CurrentRefreshRate" if row[key].as_u64().unwrap_or_default() <= 1 => {
                                continue;
                            }
                            "CurrentRefreshRate" => format!("{text} Hz"),
                            "ConfiguredClockSpeed" => format!("{text} MHz"),
                            "NetEnabled" => format!("Etkin • {text}"),
                            _ => text,
                        });
                    }
                    items.push((label, parts, true));
                }
            }
        }
    }
    if !found {
        return Err("Donanım bilgileri alınamadı.".into());
    }
    if json {
        serde_json::to_writer(std::io::stdout().lock(), &items).map_err(|e| e.to_string())?;
    } else {
        for (label, parts, _) in items {
            println!("{label} • {}", parts.join(" • "));
        }
    }
    Ok(())
}
fn firewall_state(value: &Value) -> Option<bool> {
    match value.as_u64() {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => value.as_bool(),
    }
}
fn tpm_version() -> Result<&'static str, String> {
    use windows_sys::Win32::System::TpmBaseServices::{TPM_DEVICE_INFO, Tbsi_GetDeviceInfo};
    let mut info = TPM_DEVICE_INFO::default();
    // SAFETY: TBS receives the size of the writable native output structure.
    let rc = unsafe { Tbsi_GetDeviceInfo(size_of_val(&info) as u32, (&raw mut info).cast()) };
    if rc != 0 {
        return Err(format!("TBS • 0x{rc:08X}"));
    }
    match info.tpmVersion {
        1 => Ok("TPM 1.2"),
        2 => Ok("TPM 2.0"),
        _ => Err("Donanım sürümü belirlenemedi.".into()),
    }
}
pub fn security(json: bool) -> Result<(), String> {
    use crate::security_report::Item;
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    fn item(name: &str, enabled: Option<bool>, detail: String) -> Item {
        Item {
            name: name.into(),
            enabled,
            state: match enabled {
                Some(true) => "Etkin",
                Some(false) => "Devre dışı",
                None => "Bilinmiyor",
            }
            .into(),
            detail,
        }
    }
    fn query(
        namespace: &'static str,
        class: &'static str,
        fields: &[&'static str],
    ) -> Result<Vec<Value>, String> {
        Session::open(namespace).and_then(|s| s.rows(class, fields, ""))
    }
    let mut rows = vec![];
    match query(
        r"ROOT\Microsoft\Windows\Defender",
        "MSFT_MpComputerStatus",
        &[
            "AntivirusEnabled",
            "RealTimeProtectionEnabled",
            "AntivirusSignatureLastUpdated",
            "AntivirusSignatureAge",
        ],
    )
    .and_then(|r| {
        r.into_iter()
            .next()
            .ok_or_else(|| "Kayıt bulunamadı.".to_string())
    }) {
        Ok(d) => {
            rows.push(item(
                "Defender antivirüs",
                d["AntivirusEnabled"].as_bool(),
                format!(
                    "Son imza {} • İmza yaşı (gün) {}",
                    date(&field(&d, "AntivirusSignatureLastUpdated")),
                    field(&d, "AntivirusSignatureAge")
                ),
            ));
            rows.push(item(
                "Gerçek zamanlı koruma",
                d["RealTimeProtectionEnabled"].as_bool(),
                "Microsoft Defender".into(),
            ));
        }
        Err(e) => rows.push(item("Defender", None, e)),
    }
    let secure = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State")
        .and_then(|k| k.get_value::<u32, _>("UEFISecureBootEnabled"));
    rows.push(match secure {
        Ok(v) => item(
            "Güvenli Önyükleme",
            match v {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            "Windows tarafından bildirilen UEFI durumu".into(),
        ),
        Err(e) => item("Güvenli Önyükleme", None, e.to_string()),
    });
    let version = tpm_version();
    let mut tpm = item(
        "Güvenilir Platform Modülü",
        None,
        "TPM • Algılanan donanım sürümü".into(),
    );
    if let Ok(v) = &version {
        tpm.state = v.to_string()
    }
    match query(
        r"ROOT\CIMV2\Security\MicrosoftTpm",
        "Win32_Tpm",
        &[
            "SpecVersion",
            "IsEnabled_InitialValue",
            "IsActivated_InitialValue",
        ],
    ) {
        Ok(v) if !v.is_empty() => {
            let r = &v[0];
            if version.is_err() {
                tpm.state = field(r, "SpecVersion");
            }
            tpm.detail = format!(
                "TPM • Etkin mi? {} • Etkinleştirildi mi? {}",
                field(r, "IsEnabled_InitialValue"),
                field(r, "IsActivated_InitialValue")
            );
        }
        _ => {
            if let Err(e) = version {
                tpm.detail = e
            }
        }
    }
    rows.push(tpm);
    const NET: &str = r"ROOT\StandardCimv2";
    let profiles = query(
        NET,
        "MSFT_NetConnectionProfile",
        &["InterfaceAlias", "NetworkCategory"],
    );
    match query(NET, "MSFT_NetFirewallProfile", &["Name", "Enabled"]) {
        Ok(list) if !list.is_empty() => {
            for r in list {
                let name = field(&r, "Name");
                let (label, id) = match name.as_str() {
                    "Domain" => ("Etki alanı", Some(2)),
                    "Private" => ("Özel ağ", Some(1)),
                    "Public" => ("Ortak ağ", Some(0)),
                    _ => (name.as_str(), None),
                };
                let active = profiles.as_ref().ok().zip(id).and_then(|(v, id)| {
                    if v.iter().any(|r| r["NetworkCategory"].as_u64() == Some(id)) {
                        Some(true)
                    } else if !v.is_empty()
                        && v.iter()
                            .all(|r| matches!(r["NetworkCategory"].as_u64(), Some(0..=2)))
                    {
                        Some(false)
                    } else {
                        None
                    }
                });
                rows.push(item(
                    &format!("Güvenlik duvarı • {label}"),
                    firewall_state(&r["Enabled"]),
                    match active {
                        Some(true) => "Bağlı ağ profili",
                        Some(false) => "Diğer profil",
                        None => "Profil kullanımı bilinmiyor",
                    }
                    .into(),
                ));
            }
        }
        Ok(_) => rows.push(item("Güvenlik duvarı", None, "Kayıt bulunamadı.".into())),
        Err(e) => rows.push(item("Güvenlik duvarı", None, e)),
    }
    match profiles {
        Ok(list) => {
            for r in list {
                let mut n = item(
                    &format!("Ağ • {}", field(&r, "InterfaceAlias")),
                    None,
                    "Bağlantı türü".into(),
                );
                n.state = match r["NetworkCategory"].as_u64() {
                    Some(0) => "Ortak",
                    Some(1) => "Özel",
                    Some(2) => "Etki alanı",
                    _ => "Bilinmiyor",
                }
                .into();
                rows.push(n);
            }
        }
        Err(e) => rows.push(item("Ağ", None, e)),
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&rows).map_err(|e| e.to_string())?
        )
    } else {
        for r in rows {
            println!("{} • {} • {}", r.name, r.state, r.detail)
        }
    }
    Ok(())
}
pub fn driver_rows() -> Result<Vec<crate::driver_model::Driver>, String> {
    use crate::driver_model::{Driver, inf};
    let mut rows = wmi::query(
        "Win32_PnPSignedDriver",
        &[
            "InfName",
            "DeviceName",
            "DriverProviderName",
            "DriverVersion",
            "DriverDate",
            "DeviceClass",
            "IsSigned",
        ],
    )?;
    rows.retain(|row| {
        row["DeviceName"]
            .as_str()
            .is_some_and(|name| !name.trim().is_empty())
    });
    let mut items = rows
        .into_iter()
        .map(|r| Driver {
            name: field(&r, "DeviceName"),
            category: field(&r, "DeviceClass"),
            provider: field(&r, "DriverProviderName"),
            version: field(&r, "DriverVersion"),
            inf: field(&r, "InfName"),
            signed: r["IsSigned"].as_bool(),
            date: date(&field(&r, "DriverDate")),
        })
        .collect::<Vec<_>>();
    items.sort_unstable();
    items.dedup();
    items.sort_by_cached_key(|d| (!inf(&d.inf), d.name.to_lowercase()));
    Ok(items)
}
pub fn drivers(json: bool) -> Result<(), String> {
    let items = driver_rows()?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&items).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("{} sürücü", items.len());
    for d in items {
        let signed = match d.signed {
            Some(true) => "Evet",
            Some(false) => "Hayır",
            None => "Bilinmiyor",
        };
        println!(
            "{} • {} • {} • {} • {} • {} • İmzalı {signed}",
            d.inf, d.name, d.provider, d.version, d.date, d.category
        );
    }
    Ok(())
}
fn battery_row(r: &Value) -> crate::power_report::Battery {
    let status = match r["BatteryStatus"].as_u64() {
        Some(1) => "Pille çalışıyor",
        Some(2) => "Prize bağlı",
        Some(3) => "Tam dolu",
        Some(4) => "Düşük",
        Some(5) => "Kritik",
        Some(6..=9) => "Şarj oluyor",
        Some(11) => "Kısmen dolu",
        _ => "Bilinmiyor",
    };
    crate::power_report::Battery {
        name: field(r, "Name"),
        status: status.into(),
        charge: r["EstimatedChargeRemaining"].as_u64().filter(|n| *n <= 100),
        minutes: r["EstimatedRunTime"].as_u64().filter(|n| *n < 71582788),
    }
}
pub fn battery(json: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let scheme = crate::actions::active();
    let plan = scheme
        .clone()
        .and_then(|id| crate::actions::active_name(&id));
    let batteries = wmi::query(
        "Win32_Battery",
        &[
            "Name",
            "BatteryStatus",
            "EstimatedChargeRemaining",
            "EstimatedRunTime",
        ],
    )
    .map(|rows| rows.iter().map(battery_row).collect::<Vec<_>>());
    if json {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: a writable, correctly sized structure lives through this synchronous call.
        let ok = unsafe { GetSystemPowerStatus(&mut status) } != 0;
        let flag = |v: u8| (ok && v < 2).then_some(v == 1);
        let report = crate::power_report::Power {
            plan,
            settings: scheme.and_then(|id| crate::actions::power_settings(&id)),
            batteries,
            plugged: flag(status.ACLineStatus),
            saver: flag(status.SystemStatusFlag),
        };
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("Güç planı • {}", plan?);
    let batteries = batteries?;
    if batteries.is_empty() {
        println!("Pil algılanmadı.")
    }
    for item in batteries {
        let charge = item
            .charge
            .map_or_else(|| "Bilinmiyor".into(), |n| format!("%{n}"));
        println!("{} • {} • {charge}", item.name, item.status);
        if let Some(n) = item.minutes {
            println!("Tahmini kalan süre • {n} dakika");
        }
    }
    Ok(())
}

fn installed_date(v: &str) -> Option<chrono::NaiveDate> {
    ["%m/%d/%Y", "%Y-%m-%d", "%d.%m.%Y"]
        .iter()
        .find_map(|f| chrono::NaiveDate::parse_from_str(v.trim(), f).ok())
}
pub fn updates() -> Result<(), String> {
    let mut rows = wmi::query(
        "Win32_QuickFixEngineering",
        &["HotFixID", "Description", "InstalledOn"],
    )?;
    let installed = |r: &Value| installed_date(r["InstalledOn"].as_str()?);
    rows.sort_by_cached_key(|r| std::cmp::Reverse(installed(r)));
    for r in rows.into_iter().take(25) {
        let date = installed(&r).map_or_else(
            || field(&r, "InstalledOn"),
            |d| d.format("%d.%m.%Y").to_string(),
        );
        println!(
            "{date} • {} • {}",
            field(&r, "HotFixID"),
            field(&r, "Description")
        );
    }
    Ok(())
}
use crate::console::console_text;
fn report(name: &str, args: &[&str]) -> Result<(), String> {
    let out = crate::console::system_tool(name)?
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    for stream in [&out.stdout, &out.stderr] {
        let text = console_text(stream);
        if !text.trim().is_empty() {
            println!("{}", text.trim())
        }
    }
    if !out.status.success() {
        println!("Sorgu tamamlanamadı • {}", out.status)
    }
    Ok(())
}
pub fn power(json: bool) -> Result<(), String> {
    let mut rows = Vec::new();
    for (title, option) in [
        ("Güç planları", "/list"),
        ("Desteklenen uyku durumları", "/a"),
        ("Son uyandırma", "/lastwake"),
        ("Uyandırma zamanlayıcıları", "/waketimers"),
        ("Uykuyu engelleyen istekler", "/requests"),
    ] {
        let result = crate::console::system_tool("powercfg.exe")
            .and_then(|mut cmd| cmd.arg(option).output().map_err(|e| e.to_string()))
            .and_then(|out| {
                let body = [console_text(&out.stdout), console_text(&out.stderr)]
                    .join("\n")
                    .trim()
                    .to_owned();
                if out.status.success() {
                    Ok(body)
                } else {
                    Err(format!("{body}\nSorgu tamamlanamadı • {}", out.status))
                }
            });
        if !json {
            println!(
                "powercfg {option}\n{}",
                match &result {
                    Ok(s) | Err(s) => s,
                }
            );
        }
        rows.push(crate::power_report::Diagnostic {
            title: title.into(),
            option: option.into(),
            result,
        });
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&rows).map_err(|e| e.to_string())?
        )
    }
    Ok(())
}
fn volume_usage(total: u64, free: u64) -> String {
    if total == 0 || free > total {
        return "Bilinmiyor".into();
    }
    let warning = if free <= total / 10 {
        " • Alan azaldı"
    } else {
        ""
    };
    format!(
        "%{:.1}{warning}",
        (total - free) as f64 * 100. / total as f64
    )
    .replace('.', ",")
}
fn health_label(r: &Value) -> &'static str {
    match r["HealthStatus"].as_u64() {
        Some(0) => "Sağlıklı",
        Some(1) => "Uyarı",
        Some(2) => "Sağlıksız",
        _ => "Bilinmiyor",
    }
}
pub fn overview() -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    for r in wmi::query("Win32_OperatingSystem", &["LastBootUpTime", "Caption"])? {
        let boot = field(&r, "LastBootUpTime");
        let uptime = boot
            .get(..14)
            .and_then(|text| chrono::NaiveDateTime::parse_from_str(text, "%Y%m%d%H%M%S").ok())
            .map(|start| chrono::Local::now().naive_local() - start)
            .filter(|d| d.num_seconds() >= 0)
            .map(|d| {
                format!(
                    "{} gün {:02}:{:02}:{:02}",
                    d.num_days(),
                    d.num_hours() % 24,
                    d.num_minutes() % 60,
                    d.num_seconds() % 60
                )
            })
            .unwrap_or_else(|| "Bilinmiyor".into());
        lines.push(format!(
            "{} • Son açılış {} • Çalışma süresi {uptime}",
            field(&r, "Caption"),
            date(&boot)
        ));
    }
    let storage = Session::open(r"ROOT\Microsoft\Windows\Storage");
    let read = |class, fields: &[&'static str]| {
        storage
            .as_ref()
            .map_err(Clone::clone)?
            .rows(class, fields, "")
    };
    match read(
        "MSFT_PhysicalDisk",
        &["FriendlyName", "HealthStatus", "OperationalStatus"],
    ) {
        Ok(rows) => {
            for r in rows {
                let codes = r["OperationalStatus"]
                    .as_array()
                    .map(|v| {
                        v.iter()
                            .map(|status| match status.as_u64() {
                                Some(0) => "Bilinmiyor".into(),
                                Some(2) => "Normal".into(),
                                Some(3) => "Performans düştü".into(),
                                Some(5) => "Arıza bekleniyor".into(),
                                Some(6) => "Hata".into(),
                                Some(7) => "Kurtarılamayan hata".into(),
                                Some(10) => "Durdu".into(),
                                Some(12) => "İletişim yok".into(),
                                _ => format!("Durum kodu {status}"),
                            })
                            .collect::<Vec<String>>()
                            .join(", ")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Bilinmiyor".into());
                lines.push(format!(
                    "{} • {} • İşletim durumu {codes}",
                    field(&r, "FriendlyName"),
                    health_label(&r)
                ));
            }
        }
        Err(e) => lines.push(format!("Fiziksel diskler • {e}")),
    }
    match read(
        "MSFT_Volume",
        &["DriveLetter", "HealthStatus", "SizeRemaining", "Size"],
    ) {
        Ok(rows) => {
            for r in rows {
                let Some(letter) = r["DriveLetter"]
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .map(char::from)
                    .or_else(|| r["DriveLetter"].as_str()?.chars().next())
                    .filter(char::is_ascii_alphabetic)
                else {
                    continue;
                };
                let left = r["SizeRemaining"].as_u64();
                let usage = r["Size"]
                    .as_u64()
                    .zip(left)
                    .map(|(n, f)| volume_usage(n, f))
                    .unwrap_or_else(|| "Bilinmiyor".into());
                let free = if left == Some(0) {
                    "0 GiB".into()
                } else {
                    capacity(left)
                };
                lines.push(format!(
                    "{letter}: • {} • Boş {free} • Doluluk {usage}",
                    health_label(&r)
                ));
            }
        }
        Err(e) => lines.push(format!("Birimler • {e}")),
    }
    if [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
    ]
    .iter()
    .any(|key| RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(key).is_ok())
    {
        lines.push("Windows yeniden başlatma bekliyor.".into());
    }
    Ok(lines)
}
pub fn disk() -> Result<(), String> {
    let storage = Session::open(r"ROOT\Microsoft\Windows\Storage");
    let query = |class, fields: &[&'static str]| {
        storage
            .as_ref()
            .map_err(Clone::clone)?
            .rows(class, fields, "")
    };
    match query(
        "MSFT_PhysicalDisk",
        &[
            "DeviceId",
            "FriendlyName",
            "MediaType",
            "HealthStatus",
            "Size",
        ],
    ) {
        Ok(rows) => {
            for r in rows {
                let kind = match r["MediaType"].as_u64() {
                    Some(3) => "HDD",
                    Some(4) => "SSD",
                    Some(5) => "SCM",
                    _ => "Bilinmiyor",
                };
                let health = health_label(&r);
                println!(
                    "Disk {} • {} • {kind} • {health} • {}",
                    field(&r, "DeviceId"),
                    field(&r, "FriendlyName"),
                    capacity(r["Size"].as_u64())
                );
            }
        }
        Err(e) => println!("Fiziksel diskler • {e}"),
    }
    match query(
        "MSFT_StorageReliabilityCounter",
        &[
            "DeviceId",
            "Temperature",
            "Wear",
            "PowerOnHours",
            "ReadErrorsUncorrected",
            "WriteErrorsUncorrected",
        ],
    ) {
        Ok(rows) => {
            for r in rows {
                println!(
                    "Disk {} • Sıcaklık (°C) {} • Aşınma (%) {} • Çalışma (saat) {} • Düzeltilemeyen okuma/yazma hataları {}/{}",
                    field(&r, "DeviceId"),
                    field(&r, "Temperature"),
                    field(&r, "Wear"),
                    field(&r, "PowerOnHours"),
                    field(&r, "ReadErrorsUncorrected"),
                    field(&r, "WriteErrorsUncorrected")
                );
            }
        }
        Err(e) => println!("Güvenilirlik sayaçları • {e}"),
    }
    println!("TRIM bildirim ilkesi • 0 izin veriyor, 1 engelliyor");
    if let Err(e) = report("fsutil.exe", &["behavior", "query", "DisableDeleteNotify"]) {
        println!("{e}")
    }
    for r in Session::open(CIMV2)?.rows(
        "Win32_LogicalDisk",
        &["DeviceID", "VolumeName", "FreeSpace", "Size"],
        "WHERE DriveType=3",
    )? {
        println!(
            "{} {} • Boş {} • Toplam {}",
            field(&r, "DeviceID"),
            field(&r, "VolumeName"),
            capacity(r["FreeSpace"].as_u64()),
            capacity(r["Size"].as_u64())
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unspecified_firewall_policy_is_not_disabled() {
        for (v, expected) in [(0, Some(false)), (1, Some(true)), (2, None), (65535, None)] {
            assert_eq!(firewall_state(&Value::from(v)), expected);
        }
        assert_eq!(firewall_state(&Value::Null), None);
        assert_eq!(firewall_state(&Value::Bool(true)), Some(true));
    }
    #[test]
    fn battery_missing_values_are_not_zero() {
        let unknown = battery_row(
            &serde_json::json!({"EstimatedChargeRemaining":255,"EstimatedRunTime":71582788}),
        );
        assert!(unknown.charge.is_none() && unknown.minutes.is_none());
        let live = battery_row(
            &serde_json::json!({"BatteryStatus":6,"EstimatedChargeRemaining":0,"EstimatedRunTime":85}),
        );
        assert_eq!(live.charge, Some(0));
        assert_eq!(live.minutes, Some(85));
        assert_eq!(live.status, "Şarj oluyor");
    }
    #[test]
    fn volume_alert_preserves_boundary() {
        assert!(volume_usage(100, 10).contains("Alan azaldı"));
        assert!(!volume_usage(100, 11).contains("Alan azaldı"));
        assert_eq!(volume_usage(0, 0), "Bilinmiyor");
        assert_eq!(volume_usage(100, 0), "%100,0 • Alan azaldı");
    }
    #[test]
    fn inventory_preserves_unknowns_and_dates() {
        assert_eq!(date("20261212103301.000000+180"), "12.12.2026 10:33");
        assert_eq!(capacity(Some(8589934592)), "8,00 GiB");
        assert_eq!(
            field(&serde_json::json!({"v":"Default string"}), "v"),
            "Bilinmiyor"
        );
        assert_eq!(
            installed_date("12/13/2026").unwrap(),
            installed_date("13.12.2026").unwrap()
        );
        assert!(installed_date("32/13/2026").is_none());
        assert_eq!(capacity(None), "Bilinmiyor");
    }
}
