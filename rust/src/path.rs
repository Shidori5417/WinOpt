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
fn register(hkcu: &RegKey, exe: &Path, enable: bool) -> io::Result<()> {
    let invalid = || io::Error::other("WinOpt için geçerli bir yerel klasör gerekiyor.");
    let dir = exe.parent().and_then(Path::to_str).ok_or_else(invalid)?;
    if !exe.is_file() || dir.contains(['%', ';']) || dir.starts_with(r"\\") {
        return Err(invalid());
    }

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

    Ok(())
}
fn shortcut(exe: &Path, file: &Path) -> windows::core::Result<()> {
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    // Both entry points run on a fresh main thread. Release COM objects before uninitializing.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe))?;
            link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap()))?;
            let persist: IPersistFile = link.cast()?;
            persist.Save(&HSTRING::from(file), true)
        })();
        CoUninitialize();
        result
    }
}

fn programs(create: bool) -> io::Result<std::path::PathBuf> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    unsafe {
        let flags = if create {
            KF_FLAG_CREATE
        } else {
            KF_FLAG_DEFAULT
        };
        let raw = SHGetKnownFolderPath(&FOLDERID_Programs, flags, None)?;
        use std::os::windows::ffi::OsStringExt;
        let name = std::ffi::OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        Ok(name.into())
    }
}

fn activate_at(hkcu: &RegKey, menu: &Path, target: &Path, from: Option<&Path>) -> io::Result<bool> {
    let dir = target
        .to_str()
        .ok_or_else(|| io::Error::other("Geçersiz kurulum klasörü."))?;
    let settings = hkcu.create_subkey(SETTINGS)?.0;
    let owned = value(&settings, "RustInstallDir")?;
    if let Some(source) = from
        && !owned
            .as_ref()
            .is_some_and(|old| source.to_str().is_some_and(|s| same(old, s)))
    {
        return Ok(false);
    }
    let exe = target.join("winopt.exe");
    let link = menu.join("WinOpt Rust.lnk");
    if !exe.is_file() || (link.try_exists()? && owned.is_none()) {
        return Err(io::Error::other(
            "Kurulum dosyası eksik veya Başlat kısayolu başka bir uygulamaya ait.",
        ));
    }
    let stage = menu.join(format!(
        "WinOpt-{}-{}.lnk",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    shortcut(&exe, &stage)?;
    let result = (|| {
        if from.is_none()
            || (settings.get_value::<u32, _>("PathDisabled").unwrap_or(0) == 0
                && value(&settings, "WinOptPath")?.is_some_and(|registered| {
                    from.and_then(Path::to_str)
                        .is_some_and(|s| same(s, &registered))
                }))
        {
            register(hkcu, &exe, true)?;
        }
        std::fs::rename(&stage, &link)?;
        settings.set_value("RustInstallDir", &dir)?;
        Ok(true)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(stage);
    }
    result
}

pub(crate) fn activate(target: &Path, from: Option<&Path>) -> Result<bool, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if from.is_some()
        && hkcu
            .open_subkey(SETTINGS)
            .and_then(|k| k.get_value::<String, _>("RustInstallDir"))
            .is_err()
    {
        return Ok(false);
    }
    programs(true)
        .and_then(|menu| activate_at(&hkcu, &menu, target, from))
        .map_err(|e| format!("Başlat ve komut kaydı güncellenemedi • {e}"))
}

fn shortcut_target(file: &Path) -> io::Result<String> {
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    // Read the stored path without invoking Resolve or starting the target.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let persist: IPersistFile = link.cast()?;
            persist.Load(&HSTRING::from(file), STGM_READ)?;
            let mut buf = vec![0u16; 32768];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            let end = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
            if end == 0 {
                return Err(io::Error::other("Kısayol hedefi boş"));
            }
            Ok(String::from_utf16_lossy(&buf[..end]))
        })();
        CoUninitialize();
        result
    }
}

fn path_target(raw: &std::ffi::OsStr) -> Option<String> {
    std::env::split_paths(raw)
        .filter(|dir| dir.is_absolute() && !dir.as_os_str().to_string_lossy().starts_with(r"\\"))
        .map(|dir| dir.join("winopt.exe"))
        .find(|exe| exe.is_file())
        .map(|exe| exe.display().to_string())
}

// Reporting only. Registration and removal retain their exact ownership checks.
fn same_status_target(a: &str, b: &str) -> bool {
    if same(a, b) {
        return true;
    }
    let local = |s: &str| {
        let p = Path::new(s.trim().trim_matches('"'));
        if !p.is_absolute()
            || !matches!(p.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
        {
            return None;
        }
        p.canonicalize().ok()
    };
    matches!((local(a),local(b)),(Some(left),Some(right)) if left==right)
}

fn status(
    hkcu: &RegKey,
    current: &Path,
    menu: io::Result<std::path::PathBuf>,
    raw: &std::ffi::OsStr,
) -> String {
    let read = |key, name| {
        hkcu.open_subkey(key)
            .and_then(|k| k.get_value::<String, _>(name))
    };
    let install = read(SETTINGS, "RustInstallDir")
        .map(|dir| Path::new(&dir).join("winopt.exe").display().to_string());
    let start = menu.and_then(|m| {
        let file = m.join("WinOpt Rust.lnk");
        std::fs::metadata(&file)?;
        shortcut_target(&file)
    });
    let current = current.display().to_string();
    let mut report = format!("WinOpt {}\nBu kopya • {current}", env!("CARGO_PKG_VERSION"));
    let mut differs = false;
    for (label, target) in [
        ("Kurulum", install),
        ("Başlat", start),
        ("Komut kaydı", read(KEY, "")),
        (
            "Bu oturumun PATH hedefi (yerel)",
            path_target(raw).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound)),
        ),
    ] {
        let text = match target {
            Ok(path) if same_status_target(&path, &current) => "Bu kopya".to_owned(),
            Ok(path) => {
                differs = true;
                path
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => "Kayıt yok".into(),
            Err(_) => "Okunamadı".into(),
        };
        report.push_str(&format!("\n{label} • {text}"));
    }
    if differs {
        report.push_str("\nFarklı bir kopya kayıtlı olabilir. PATH değiştiyse yeni terminal açın. Başlat hedefini güncellemek için istediğiniz sürümün kurulumunu çalıştırın.");
    }
    report
}

pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [] => {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("winopt.exe");
            let raw = std::env::var_os("PATH").unwrap_or_default();
            println!(
                "{}",
                status(
                    &RegKey::predef(HKEY_CURRENT_USER),
                    &exe,
                    programs(false),
                    &raw
                )
            );
            Ok(())
        }
        [op, yes] if matches!(op.as_str(), "enable" | "disable") && yes == "--yes" => {
            let exe = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name("winopt.exe");
            register(&RegKey::predef(HKEY_CURRENT_USER), &exe, op == "enable")
                .map_err(|e| e.to_string())?;
            println!("Komut kaydı güncellendi. Yeni terminal açın.");
            Ok(())
        }
        _ => Err("path [enable|disable --yes]".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_switches_only_its_own_registration() {
        let id = format!(
            "WinOptInstallTest-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        );
        let menu = std::env::temp_dir().join(&id);
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let base = root.create_subkey(&id).unwrap().0;
        let a = menu.join("Türkçe 1");
        let b = menu.join("Türkçe 2");
        for v in [&a, &b] {
            std::fs::create_dir_all(v).unwrap();
            std::fs::write(v.join("winopt.exe"), []).unwrap();
        }
        let env = base.create_subkey("Environment").unwrap().0;
        env.set_value("Path", &"C:\\tools").unwrap();
        assert!(activate_at(&base, &menu, &a, None).unwrap());
        assert!(activate_at(&base, &menu, &a, None).unwrap());
        assert!(activate_at(&base, &menu, &b, Some(&a)).unwrap());
        assert!(!activate_at(&base, &menu, &a, Some(&a)).unwrap());
        assert_eq!(
            env.get_value::<String, _>("Path").unwrap(),
            format!("C:\\tools;{}", b.display())
        );
        assert_eq!(
            base.open_subkey(KEY)
                .unwrap()
                .get_value::<String, _>("")
                .unwrap(),
            b.join("winopt.exe").to_str().unwrap()
        );
        assert!(menu.join("WinOpt Rust.lnk").metadata().unwrap().len() > 0);
        let exe = b.join("winopt.exe");
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        let mut buf = vec![0u16; 32768];
        // SAFETY: NUL-terminated source, destination length in UTF-16 code units.
        let len = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
                wide.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        } as usize;
        if len > 0 && len < buf.len() {
            let short = String::from_utf16(&buf[..len]).unwrap();
            assert!(same_status_target(&short, exe.to_str().unwrap()));
            assert!(!same_status_target(
                &short,
                a.join("winopt.exe").to_str().unwrap()
            ));
        }
        assert!(!same_status_target("missing.exe", "another.exe"));
        let paths = std::env::join_paths([&a, &b]).unwrap();
        let stale = status(&base, &exe, Ok(menu.clone()), &paths);
        assert!(stale.contains("Başlat • Bu kopya"), "{stale}");
        assert!(stale.contains("Kurulum • Bu kopya"));
        assert!(stale.contains("Farklı bir kopya"));
        assert!(stale.contains(&a.join("winopt.exe").display().to_string()));
        let active = status(&base, &exe, Ok(menu.clone()), b.as_os_str());
        assert!(!active.contains("Farklı bir kopya"), "{active}");
        register(&base, &b.join("winopt.exe"), false).unwrap();
        assert!(activate_at(&base, &menu, &a, Some(&b)).unwrap());
        assert_eq!(env.get_value::<String, _>("Path").unwrap(), "C:\\tools");
        root.delete_subkey_all(&id).unwrap();
        std::fs::remove_dir_all(menu).unwrap();
    }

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
