//! Fixed Windows servicing commands shared by the desktop and CLI.
use std::{
    io::Read,
    process::Stdio,
    sync::atomic::{AtomicU8, Ordering},
};
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

pub struct Task {
    pub key: &'static str,
    pub title: &'static str,
    pub exe: &'static str,
    pub options: &'static [&'static str],
    pub repair: bool,
}
pub const TASKS: [Task; 5] = [
    Task {
        key: "check",
        title: "Hızlı denetim",
        exe: "dism.exe",
        options: &["/Online", "/Cleanup-Image", "/CheckHealth"],
        repair: false,
    },
    Task {
        key: "scan",
        title: "Bileşen deposunu tara",
        exe: "dism.exe",
        options: &["/Online", "/Cleanup-Image", "/ScanHealth"],
        repair: false,
    },
    Task {
        key: "verify",
        title: "Sistem dosyalarını doğrula",
        exe: "sfc.exe",
        options: &["/verifyonly"],
        repair: false,
    },
    Task {
        key: "repair-image",
        title: "Bileşen deposunu onar",
        exe: "dism.exe",
        options: &["/Online", "/Cleanup-Image", "/RestoreHealth"],
        repair: true,
    },
    Task {
        key: "repair-files",
        title: "Sistem dosyalarını onar",
        exe: "sfc.exe",
        options: &["/scannow"],
        repair: true,
    },
];
impl Task {
    pub fn line(&self) -> String {
        format!("{} {}", self.exe, self.options.join(" "))
    }
}
pub fn resolve(args: &[&str]) -> Result<&'static Task, String> {
    TASKS
        .iter()
        .find(|task| {
            if task.repair {
                args == [task.key, "--yes"]
            } else {
                args == [task.key]
            }
        })
        .ok_or_else(|| {
            "maintenance check | scan | verify | repair-image --yes | repair-files --yes".into()
        })
}
fn text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[255, 254]) || bytes.contains(&0) {
        let units: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p))
            .collect();
        return String::from_utf16_lossy(&units)
            .trim_start_matches('\u{feff}')
            .replace('\0', "");
    }
    crate::console::console_text(bytes)
}
fn percent(line: &str) -> Option<u8> {
    let (left, right) = line.rsplit_once('%')?;
    let numeric = |c: char| c.is_ascii_digit() || c == ',' || c == '.';
    let suffix = left.trim_end().rsplit(|c| !numeric(c)).next()?;
    let n = if suffix.is_empty() {
        right.trim_start().split(|c| !numeric(c)).next()?
    } else {
        suffix
    };
    let n = n.replace(',', ".").parse::<f32>().ok()?;
    (0.0..=100.0).contains(&n).then_some(n as u8)
}
fn drain(mut reader: impl Read, progress: Option<&AtomicU8>) -> std::io::Result<String> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let mut output = Vec::new();
    let mut line = String::new();
    let mut buf = [0u8; 8192];
    let mut truncated = false;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if let Some(value) = progress {
            // DISM and SFC use CR or backspace to update the same console line.
            // Numeric ASCII bytes are identical in OEM and UTF-16LE after dropping NULs.
            for &b in &buf[..n] {
                match b {
                    b'\r' | b'\n' | 8 => {
                        if let Some(v) = percent(&line) {
                            value.store(v, Ordering::Relaxed)
                        }
                        line.clear()
                    }
                    0 => (),
                    _ => {
                        if line.len() >= 512 {
                            line.drain(..256);
                        }
                        line.push(if b.is_ascii() { b as char } else { ' ' });
                    }
                }
            }
            if line.trim_end().ends_with('%')
                && let Some(v) = percent(&line)
            {
                value.store(v, Ordering::Relaxed)
            }
        }
        let take = n.min(LIMIT - output.len());
        output.extend_from_slice(&buf[..take]);
        truncated |= take < n;
    }
    if let (Some(value), Some(v)) = (progress, percent(&line)) {
        value.store(v, Ordering::Relaxed)
    }
    let decoded = text(&output).replace(['\r', '\u{8}'], "\n");
    let mut lines = Vec::new();
    for line in decoded.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if percent(line).is_some()
            && lines
                .last()
                .is_some_and(|prev: &&str| percent(prev).is_some())
        {
            lines.pop();
        }
        lines.push(line);
    }
    if truncated {
        lines.push("Çıktı 2 MiB ile sınırlandı.")
    }
    Ok(lines.join("\n"))
}
pub fn run(args: &[&str], progress: &AtomicU8) -> Result<String, String> {
    let task = resolve(args)?;
    // SAFETY: queries only the current token, with no arguments.
    if unsafe { IsUserAnAdmin() } == 0 {
        return Err("Windows bakım araçları için WinOpt’u yönetici olarak açın.".into());
    }
    let mut child = crate::console::system_tool(task.exe)?
        .args(task.options)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let err = child.stderr.take().ok_or("Hata kanalı açılamadı.")?;
    let errors = std::thread::spawn(move || drain(err, None));
    let out = drain(
        child.stdout.take().ok_or("Çıktı kanalı açılamadı.")?,
        Some(progress),
    );
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors
        .join()
        .map_err(|_| "Hata çıktısı alınamadı.")?
        .map_err(|e| e.to_string())?;
    let out = out.map_err(|e| e.to_string())?;
    let mut result = format!(
        "{} • {}\nÇıkış kodu • {}\n{out}\n{errors}",
        task.title,
        task.line(),
        status
            .code()
            .map(|v| v.to_string())
            .unwrap_or_else(|| "Bilinmiyor".into())
    )
    .trim_end()
    .to_owned();
    match status.code() {
        Some(0) => Ok(result),
        Some(3010) => {
            result.push_str("\nYeniden başlatma gerekiyor.");
            Ok(result)
        }
        _ => Err(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_commands_require_explicit_repair_consent() {
        for task in TASKS {
            assert_eq!(resolve(&[task.key]).is_ok(), !task.repair);
            assert_eq!(resolve(&[task.key, "--yes"]).is_ok(), task.repair);
            assert!(resolve(&[task.key, "/Other"]).is_err());
        }
    }
    #[test]
    fn windows_output_handles_utf16_and_percentage_formats() {
        let progress = AtomicU8::new(255);
        let bytes: Vec<u8> = "\u{feff}Doğrulama\r%12 tamamlandı\r%83 tamamlandı\r\nSonuç"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let report = drain(&bytes[..], Some(&progress)).unwrap();
        assert_eq!(report, "Doğrulama\n%83 tamamlandı\nSonuç");
        assert_eq!(progress.load(Ordering::Relaxed), 83);
        assert_eq!(percent("[=== 48,5% ===]"), Some(48));
        assert_eq!(percent("100.0%"), Some(100));
        assert_eq!(percent("101%"), None);
        assert_eq!(percent("kod 3010"), None);
    }
}
