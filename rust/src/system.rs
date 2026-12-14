use std::{process::Command, time::Duration};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

fn times() -> Result<(u64, u64), String> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // GetSystemTimes includes idle ticks in kernel time.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Ok((ticks(idle), ticks(kernel) + ticks(user)))
}
fn usage(start: (u64, u64), end: (u64, u64)) -> Option<f64> {
    let idle = end.0.checked_sub(start.0)?;
    let total = end.1.checked_sub(start.1)?;
    if total == 0 {
        return None;
    }
    Some(100. * total.checked_sub(idle)? as f64 / total as f64)
}
fn measure(seconds: u32) -> Result<(), String> {
    let start = times()?;
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let mut used = 0.;
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0
            || mem.ullTotalPhys == 0
            || mem.ullAvailPhys > mem.ullTotalPhys
        {
            return Err("Bellek ölçülemedi.".into());
        }
        used += (mem.ullTotalPhys - mem.ullAvailPhys) as f64;
    }
    let cpu = usage(start, times()?).ok_or("İşlemci sayaçları tutarsız.")?;
    let gib = 1073741824.;
    println!(
        "{}   CPU %{cpu:.1}   RAM {:.2} / {:.2} GiB",
        chrono::Local::now().format("%H:%M:%S"),
        used / seconds as f64 / gib,
        mem.ullTotalPhys as f64 / gib
    );
    Ok(())
}
const HARDWARE: &str = r#"
Get-CimInstance Win32_OperatingSystem | Format-List Caption,Version,OSArchitecture,LastBootUpTime
Get-CimInstance Win32_Processor | Format-Table Name,NumberOfCores,NumberOfLogicalProcessors
Get-CimInstance Win32_VideoController | Format-Table Name,DriverVersion,CurrentRefreshRate
Get-CimInstance Win32_PhysicalMemory | Format-Table Manufacturer,DeviceLocator,ConfiguredClockSpeed,@{n='GiB';e={$_.Capacity / 1GB}}
Get-CimInstance Win32_BaseBoard | Format-Table Manufacturer,Product
Get-CimInstance Win32_BIOS | Format-Table Manufacturer,SMBIOSBIOSVersion
Get-CimInstance Win32_DiskDrive | Format-Table Model,MediaType,@{n='GiB';e={[math]::Round($_.Size / 1GB)}}
Get-CimInstance Win32_NetworkAdapter -Filter 'PhysicalAdapter=True' | Format-Table Name,NetConnectionID,NetEnabled
"#;

pub fn run(cmd: &str, args: &[String]) -> Result<(), String> {
    let mut only = Vec::new();
    let mut details = false;
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        match a.as_str() {
            "--only" if matches!(cmd, "services" | "startup") => only.extend(
                iter.next()
                    .ok_or("--only değer bekliyor")?
                    .split(',')
                    .map(str::trim),
            ),
            "--details" if matches!(cmd, "services" | "startup") => details = true,
            _ => return Err(format!("Bilinmeyen seçenek: {a}")),
        }
    }
    let script = match cmd {
        "measure" => return measure(5),
        "monitor" => {
            measure(1)?;
            return crate::sensors::report();
        }
        "hardware" => HARDWARE,
        "startup" => {
            r#"Get-CimInstance Win32_StartupCommand | Where-Object {$names.Count -eq 0 -or $_.Name -in $names} | Format-List Name,Command,Location,User"#
        }
        "services" => {
            r#"Get-CimInstance Win32_Service | Where-Object {$names.Count -eq 0 -or $_.Name -in $names} | Sort-Object Name | ForEach-Object {"$($_.Name)  •  $($_.DisplayName)  •  $($_.State) / $($_.StartMode)";if($env:WINOPT_DETAIL -eq '1'){(Get-Service -Name $_.Name).ServicesDependedOn.DisplayName; $_.PathName}}"#
        }
        "drivers" => {
            "Get-CimInstance Win32_PnPSignedDriver | Where-Object DeviceName | Sort-Object DeviceName | Format-Table DeviceName,DriverVersion,Manufacturer,IsSigned -AutoSize"
        }
        "traffic" => {
            "Get-NetAdapterStatistics | Format-Table Name,ReceivedBytes,SentBytes; Get-NetTCPConnection -State Established | Sort-Object OwningProcess | Format-Table OwningProcess,LocalPort,RemoteAddress,RemotePort"
        }
        "battery" => {
            "powercfg.exe /getactivescheme; Get-CimInstance Win32_Battery | Format-List Name,BatteryStatus,EstimatedChargeRemaining,EstimatedRunTime"
        }
        "health" => {
            "Get-PhysicalDisk | Format-Table FriendlyName,HealthStatus,OperationalStatus; Get-Volume | Where-Object DriveLetter | Format-Table DriveLetter,HealthStatus,SizeRemaining,Size; Get-WinEvent -FilterHashtable @{LogName='System';Level=1,2} -MaxEvents 12 -ErrorAction SilentlyContinue | Format-Table TimeCreated,ProviderName,Id"
        }
        "security" => {
            "Get-MpComputerStatus | Format-List AntivirusEnabled,RealTimeProtectionEnabled,AntivirusSignatureLastUpdated; Get-NetFirewallProfile | Format-Table Name,Enabled"
        }
        "updates" => {
            "Get-HotFix | Sort-Object InstalledOn -Descending | Select-Object -First 25 | Format-Table HotFixID,Description,InstalledOn"
        }
        _ => return Err("Bilinmeyen komut".into()),
    };
    // Never interpolate filters into PowerShell source.
    let ps = std::env::var_os("SystemRoot").ok_or("SystemRoot")?;
    let result=Command::new(std::path::PathBuf::from(ps).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile","-NonInteractive","-Command"])
        .arg(format!(r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ErrorActionPreference='Stop';$names=@($env:WINOPT_NAMES -split ',' | Where-Object {{$_}}); & {{ {script} }} | Out-String -Width 240;exit 0"#))
        .env("WINOPT_NAMES",only.join(",")).env("WINOPT_DETAIL",if details{"1"}else{"0"}).output().map_err(|e|e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    let output = String::from_utf8_lossy(&result.stdout);
    println!(
        "{}",
        if output.trim().is_empty() {
            "Kayıt bulunamadı."
        } else {
            output.trim_end()
        }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_usage() {
        assert_eq!(usage((10, 20), (30, 100)), Some(75.));
        assert_eq!(usage((0, 0), (0, 0)), None);
        assert_eq!(usage((5, 20), (2, 30)), None);
        assert_eq!(usage((0, 0), (20, 10)), None);
    }
}
