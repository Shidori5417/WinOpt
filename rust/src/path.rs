//! Explicit registration only. Never take over another program's App Paths entry.
use std::{io, path::Path};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use winreg::{RegKey, RegValue, enums::*};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\WinOpt.exe";
const SETTINGS: &str = r"Software\WinOpt";
fn same(a: &str, b: &str) -> bool {
    a.trim()
        .trim_matches('"')
        .trim_end_matches('\\')
        .eq_ignore_ascii_case(b.trim_end_matches('\\'))
}
fn merge(raw: &str, previous: Option<&str>, new: Option<&str>) -> (String, bool) {
    let mut parts: Vec<_> = raw
        .split(';')
        .filter(|s| !previous.is_some_and(|p| same(s, p)))
        .collect();
    if raw.is_empty() {
        parts.clear()
    }
    let mut added = false;
    if let Some(dir) = new
        && !parts.iter().any(|s| same(s, dir))
    {
        parts.push(dir);
        added = true;
    }
    (parts.join(";"), added)
}
fn value(key: &RegKey, name: &str) -> io::Result<Option<String>> {
    match key.get_value(name) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
fn register(enable: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?.with_file_name("winopt.exe");
    let invalid = || io::Error::other("WinOpt için geçerli bir yerel klasör gerekiyor.");
    let dir = exe.parent().and_then(Path::to_str).ok_or_else(invalid)?;
    if !exe.is_file() || dir.contains(['%', ';']) || dir.starts_with(r"\\") {
        return Err(invalid());
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (settings, _) = hkcu.create_subkey(SETTINGS)?;
    let prev = value(&settings, "WinOptPath")?;
    if !enable && !prev.as_deref().is_some_and(|p| same(p, dir)) {
        return Err(io::Error::other("Bu kopya kayıtlı değil."));
    }
    let (app, _) = hkcu.create_subkey(KEY)?;
    let owner = value(&app, "")?;
    if let Some(other) = &owner
        && !same(other, exe.to_str().ok_or_else(invalid)?)
        && !prev
            .as_ref()
            .is_some_and(|p| same(other, &format!(r"{p}\WinOpt.exe")))
    {
        return Err(io::Error::other("Başka bir WinOpt komutu kayıtlı."));
    }
    let (env, _) = hkcu.create_subkey("Environment")?;
    let (raw, kind) = match env.get_raw_value("Path") {
        Ok(v) if matches!(v.vtype, REG_SZ | REG_EXPAND_SZ) => {
            use winreg::types::FromRegValue;
            (String::from_reg_value(&v)?, v.vtype)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (String::new(), REG_EXPAND_SZ),
        _ => return Err(io::Error::other("PATH okunamadı.")),
    };
    let owned = settings.get_value::<u32, _>("Added").unwrap_or(0) == 1;
    let (updated, added) = merge(
        &raw,
        prev.as_deref().filter(|_| owned),
        enable.then_some(dir),
    );
    if updated.encode_utf16().count() > 32766 {
        return Err(invalid());
    }
    if enable {
        app.set_value("", &exe.to_str().ok_or_else(invalid)?)?;
        settings.set_value("WinOptPath", &dir)?;
        settings.set_value("Added", &u32::from(added))?;
    } else {
        if owner.is_some() {
            app.delete_value("")?
        }
        settings.delete_value("WinOptPath")?;
        let _ = settings.delete_value("Added");
    }
    settings.set_value("PathDisabled", &u32::from(!enable))?;
    if updated != raw {
        let bytes = updated
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        env.set_raw_value("Path", &RegValue { vtype: kind, bytes })?;
        let name: Vec<u16> = "Environment\0".encode_utf16().collect();
        // Windows consumes the string synchronously during the broadcast.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                name.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                std::ptr::null_mut(),
            );
        }
    }
    println!("Komut kaydı güncellendi. Yeni terminal açın.");
    Ok(())
}
pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            let path = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(KEY)
                .and_then(|k| k.get_value::<String, _>(""))
                .unwrap_or_else(|_| "Kayıt yok".into());
            println!("WinOpt {}\nKomut kaydı • {path}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [op, yes] if matches!(op.as_str(), "enable" | "disable") && yes == "--yes" => {
            register(op == "enable").map_err(|e| e.to_string())
        }
        _ => Err("path [enable|disable --yes]".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_respects_unowned_entries() {
        assert_eq!(
            merge(r"%USERPROFILE%\bin;C:\WinOpt", None, Some(r"c:\winopt\")),
            (r"%USERPROFILE%\bin;C:\WinOpt".into(), false)
        );
        assert_eq!(
            merge(r"C:\x;C:\old", Some(r"c:\Old"), Some(r"C:\next")),
            (r"C:\x;C:\next".into(), true)
        );
        assert_eq!(
            merge(r"C:\x;C:\old", Some(r"C:\old"), None),
            (r"C:\x".into(), false)
        );
    }
}
