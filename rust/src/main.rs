#![windows_subsystem = "windows"]
mod advice;
mod advice_view;
mod app_report;
mod app_view;
mod backup_report;
mod backup_view;
mod baseline;
mod catalog_path;
mod catalog_session;
mod chart;
mod cleanup_report;
mod cleanup_view;
mod console;
mod cpu;
mod debloat_report;
mod debloat_view;
mod desktop;
mod disk_map;
mod dns_report;
mod dns_view;
mod driver_model;
mod driver_view;
mod file_report;
mod file_view;
mod frame_view;
mod gpu;
mod gpu_counter;
mod hardware_view;
mod health_report;
mod health_view;
mod installed_report;
mod installed_view;
mod interfaces;
mod jobs;
mod journal_report;
mod journal_view;
mod lab_view;
mod library;
mod library_view;
mod maintenance;
mod maintenance_view;
mod native_catalog;
mod native_hardware;
mod native_health;
mod native_monitor;
mod native_profiles;
mod overview;
mod overview_view;
mod pages;
mod panels;
mod power_report;
mod power_view;
mod presets;
mod reports;
mod security_report;
mod security_view;
mod sensor_sources;
mod startup_report;
mod startup_view;
mod theme;
mod thermals;
mod traffic_view;
mod transfer_view;
mod tweak_report;
mod ui_preview;
mod upgrade_report;
mod upgrade_view;
mod version;
mod version_view;
#[cfg(feature = "image")]
mod visual_test;
mod wmi;
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::Write,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
    sync::Mutex,
};
const PANIC_THREAD_LIMIT: usize = 128;
const PANIC_LOC_LIMIT: usize = 256;
const PANIC_MSG_LIMIT: usize = 1024;
const PANIC_LOG_LIMIT: usize = 2048;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
static PANIC_LOCK: Mutex<()> = Mutex::new(());
thread_local! {
    static IN_PANIC: Cell<bool> = const { Cell::new(false) };
}
fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let ellipsis = "…";
    let cap = max_bytes.saturating_sub(ellipsis.len());
    let mut end = cap.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = text[..end].to_owned();
    out.push_str(ellipsis);
    out
}
fn match_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let mut h_indices = haystack.char_indices();
    let mut consumed = 0usize;
    for nc in needle.chars() {
        let (_, hc) = h_indices.next()?;
        if hc != nc && !hc.to_lowercase().eq(nc.to_lowercase()) {
            return None;
        }
        consumed += hc.len_utf8();
    }
    Some(consumed)
}
fn redact_case_insensitive(text: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(len) = match_ignore_case(rest, needle) {
            out.push_str(replacement);
            rest = &rest[len..];
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}
fn redact_users_segments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let prefix_len =
            match_ignore_case(rest, r":\users\").or_else(|| match_ignore_case(rest, ":/users/"));
        if let Some(len) = prefix_len
            && out.chars().last().is_some_and(|c| c.is_ascii_alphabetic())
        {
            out.push_str(&rest[..len]);
            rest = &rest[len..];
            let seg_end = rest
                .find(|c: char| matches!(c, '\\' | '/' | '"' | '\'') || c.is_whitespace())
                .unwrap_or(rest.len());
            if seg_end > 0 {
                out.push_str("<user>");
                rest = &rest[seg_end..];
            }
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}
fn sanitize_panic_field(raw: &str, max_bytes: usize, env_pairs: &[(&str, String)]) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut text = single_line;
    for (label, value) in env_pairs {
        text = redact_case_insensitive(&text, value, label);
    }
    text = redact_users_segments(&text);
    truncate_utf8(&text, max_bytes)
}
fn env_redaction_pairs() -> Vec<(&'static str, String)> {
    let mut pairs = [
        ("<LOCALAPPDATA>", "LOCALAPPDATA"),
        ("<APPDATA>", "APPDATA"),
        ("<USERPROFILE>", "USERPROFILE"),
        ("<TEMP>", "TEMP"),
        ("<TMP>", "TMP"),
        ("<HOME>", "HOME"),
    ]
    .into_iter()
    .filter_map(|(tag, key)| {
        let val = std::env::var_os(key)?.to_string_lossy().into_owned();
        let trimmed = val.trim_end_matches(['\\', '/']).to_owned();
        (!trimmed.is_empty()).then_some((tag, trimmed))
    })
    .collect::<Vec<_>>();
    pairs.sort_by_key(|b| std::cmp::Reverse(b.1.len()));
    pairs
}
fn format_panic_record_parts(
    thread: &str,
    loc: &str,
    payload: &str,
    env_pairs: &[(&str, String)],
) -> String {
    let thread = sanitize_panic_field(thread, PANIC_THREAD_LIMIT, env_pairs);
    let loc = sanitize_panic_field(loc, PANIC_LOC_LIMIT, env_pairs);
    let payload = sanitize_panic_field(payload, PANIC_MSG_LIMIT, env_pairs);
    let mut record = format!(
        "time={}\nversion={}\nthread={thread}\nlocation={loc}\nmessage={payload}\n",
        chrono::Local::now().to_rfc3339(),
        env!("CARGO_PKG_VERSION")
    );
    if record.len() > PANIC_LOG_LIMIT {
        record = truncate_utf8(&record, PANIC_LOG_LIMIT.saturating_sub(1));
        record.push('\n');
    }
    record
}
fn format_panic_record(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
        *s
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.as_str()
    } else {
        "Bilinmeyen panic"
    };
    let loc = info.location().map_or_else(
        || "konum yok".to_owned(),
        |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
    );
    let thread = std::thread::current().name().unwrap_or("adsız").to_owned();
    let pairs = env_redaction_pairs();
    format_panic_record_parts(&thread, &loc, payload, &pairs)
}
fn is_safe_disk_base(base: &Path) -> bool {
    let mut parts = base.components();
    matches!(
        parts.next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    ) && parts.next() == Some(Component::RootDir)
        && !parts.any(|c| matches!(c, Component::ParentDir))
        && fs::symlink_metadata(base)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}
fn ensure_safe_dir(path: &Path) -> std::io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe panic log directory",
        ));
    }
    Ok(())
}
fn write_panic_log_to(base: &Path, report: &str) -> std::io::Result<()> {
    if !is_safe_disk_base(base) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Unsafe base directory",
        ));
    }
    let winopt_dir = base.join("WinOpt");
    ensure_safe_dir(&winopt_dir)?;
    let rust_dir = winopt_dir.join("Rust");
    ensure_safe_dir(&rust_dir)?;
    let log_path = rust_dir.join("panic.log");
    if let Ok(meta) = fs::symlink_metadata(&log_path)
        && (!meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe panic log target",
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&log_path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe panic log handle",
        ));
    }
    let bounded = truncate_utf8(report, PANIC_LOG_LIMIT);
    file.set_len(0)?;
    file.write_all(bounded.as_bytes())?;
    file.flush()
}
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let already_panicking = IN_PANIC.replace(true);
        if !already_panicking {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _guard = PANIC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
                    let report = format_panic_record(info);
                    let _ = write_panic_log_to(&PathBuf::from(dir), &report);
                }
            }));
            IN_PANIC.set(false);
        }
        previous(info);
    }));
}
fn desktop_target(page: &str, preset: Option<&str>) -> Option<(usize, Option<&'static str>)> {
    let id = page.parse::<usize>().ok()?;
    pages::PAGES.get(id)?;
    let key = match preset {
        Some(key) if id == 22 => Some(presets::PRESETS.iter().find(|p| p.key == key)?.key),
        Some(_) => return None,
        None => None,
    };
    Some((id, key))
}
fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--desktop-page")
    {
        let args: Vec<_> = std::env::args_os().skip(2).collect();
        let target = match args.as_slice() {
            [page] => page.to_str().and_then(|p| desktop_target(p, None)),
            [page, key] => page
                .to_str()
                .zip(key.to_str())
                .and_then(|(p, k)| desktop_target(p, Some(k))),
            _ => None,
        };
        let Some(target) = target else {
            std::process::exit(2)
        };
        install_panic_hook();
        desktop::run(None, Some(target));
        jobs::finish_overview();
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--ui-preview" || a == "--ui")
    {
        install_panic_hook();
        if let Err(e) = ui_preview::run(std::env::args_os().nth(2).is_some_and(|a| a == "--warp")) {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            let message: Vec<_> = format!("Çizim önizlemesi açılamadı. {e}")
                .encode_utf16()
                .chain([0])
                .collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    windows_sys::w!("WinOpt UI"),
                    MB_ICONERROR,
                );
            }
            std::process::exit(1);
        }
        return;
    }
    let mut args = std::env::args_os().skip(1);
    let resume = args.next().is_some_and(|a| a == catalog_session::FLAG);
    if !resume && std::env::args_os().len() > 1 {
        // Pipe users and the portable launcher can also invoke the console binary directly.
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(u32::MAX);
        }
        let status = std::env::current_exe().and_then(|p| {
            Command::new(p.with_file_name("winopt-cli.exe"))
                .args(std::env::args_os().skip(1))
                .status()
        });
        std::process::exit(status.ok().and_then(|s| s.code()).unwrap_or(1));
    }
    let token = if resume {
        match (args.next().and_then(|s| s.into_string().ok()), args.next()) {
            (Some(value), None) => Some(value),
            _ => std::process::exit(2),
        }
    } else {
        None
    };
    install_panic_hook();
    desktop::run(token, None);
    jobs::finish_overview();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_deep_links_never_forward_commands() {
        assert_eq!(desktop_target("22", Some("oyun")), Some((22, Some("oyun"))));
        assert!(desktop_target("22", Some("--yes")).is_none());
        assert!(desktop_target("1", Some("oyun")).is_none());
        assert!(desktop_target("999", None).is_none());
    }
    #[test]
    fn panic_record_redacts_paths_sanitizes_controls_and_bounds_size() {
        let pairs = vec![
            ("<LOCALAPPDATA>", r"C:\Users\Alice\AppData\Local".to_owned()),
            ("<USERPROFILE>", r"C:\Users\Alice".to_owned()),
        ];
        let payload = format!(
            "cannot open c:\\users\\alice\\AppData\\Local\\secret.txt or D:\\Users\\Bob\\doc.txt\nlocation=spoofed\r\n{}",
            "ğ".repeat(2000)
        );
        let record = format_panic_record_parts(
            "worker\nfake",
            r"C:\Users\Alice\src\main.rs:12:3",
            &payload,
            &pairs,
        );
        assert!(record.len() <= PANIC_LOG_LIMIT, "len={}", record.len());
        assert!(!record.contains("Alice") && !record.contains("alice"));
        assert!(!record.contains("Bob"));
        assert!(record.contains("<LOCALAPPDATA>\\secret.txt"));
        assert!(record.contains(r"D:\Users\<user>\doc.txt"));
        assert!(record.contains("<USERPROFILE>\\src\\main.rs:12:3"));
        assert!(!record.contains("\nlocation=spoofed"));
        assert_eq!(record.lines().count(), 5);
    }
    #[test]
    fn panic_log_write_creates_bounded_file_and_rejects_reparse_or_non_file_targets() {
        let root = std::env::temp_dir().join(format!("winopt-panic-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let big = "a".repeat(PANIC_LOG_LIMIT + 512);
        write_panic_log_to(&root, &big).unwrap();
        let log_path = root.join(r"WinOpt\Rust\panic.log");
        let written = fs::read_to_string(&log_path).unwrap();
        assert!(written.len() <= PANIC_LOG_LIMIT);

        write_panic_log_to(&root, "short\n").unwrap();
        assert_eq!(fs::read_to_string(&log_path).unwrap(), "short\n");

        fs::remove_file(&log_path).unwrap();
        fs::create_dir(&log_path).unwrap();
        assert!(write_panic_log_to(&root, "blocked\n").is_err());

        assert!(write_panic_log_to(Path::new("relative"), "bad\n").is_err());
        assert!(write_panic_log_to(Path::new(r"\\server\share"), "bad\n").is_err());

        let junction_root = root.join("junction-base");
        let target_dir = root.join("target-dir");
        fs::create_dir_all(&target_dir).unwrap();
        fs::create_dir_all(&junction_root).unwrap();
        let link = junction_root.join("WinOpt");
        let status = Command::new("cmd")
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(write_panic_log_to(&junction_root, "must-not-follow\n").is_err());
        assert!(!target_dir.join(r"Rust\panic.log").exists());

        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&root);
    }
}
