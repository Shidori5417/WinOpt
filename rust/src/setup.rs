#![windows_subsystem = "windows"]
// Reuse the updater's archive rules, extraction and complete-tree verification.
#[allow(dead_code)]
mod cleanup_report;
#[allow(dead_code)]
mod path;
#[allow(dead_code)]
mod portable;
#[allow(dead_code)]
mod version;
mod storage {
    pub(crate) use crate::cleanup_report::size;
    pub(crate) use crate::local_dirs::{local_data, safe_dir};
}
mod local_dirs;
type Result<T> = std::result::Result<T, String>;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
fn dialog(text: &str, flags: u32) -> i32 {
    let title: Vec<_> = concat!("WinOpt Rust ", env!("CARGO_PKG_VERSION"))
        .encode_utf16()
        .chain([0])
        .collect();
    let body: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), flags) }
}
fn run(verify: bool) -> Result<()> {
    if !verify {
        if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } != 0 {
            return Err("Kurulumu yönetici yetkisi olmadan başlatın.".into());
        }
        if dialog(
            "WinOpt bu kullanıcı için kurulsun mu?\n\nBaşlat menüsüne WinOpt Rust eklenir. Kullanıcı PATH kaydı ve Çalıştır penceresindeki winopt komutu bu sürüme geçer. Önceki sürüm dosyaları korunur.\n\nKonum: %LOCALAPPDATA%\\WinOpt-Rust\\Versions",
            MB_YESNO | MB_ICONQUESTION,
        ) != IDYES
        {
            return Ok(());
        }
    }
    let target = portable::setup(
        include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip")),
        verify,
    )?;
    if !verify
        && dialog(
            "Kurulum tamamlandı. Win + R ile veya yeni bir terminalde winopt yazabilirsiniz.\n\nWinOpt şimdi açılsın mı?",
            MB_YESNO | MB_ICONINFORMATION,
        ) == IDYES
    {
        std::process::Command::new(target.join("winopt.exe"))
            .current_dir(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn matches_archive(path: &std::path::Path, expected: &[u8]) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == expected.len() as u64)
    {
        return false;
    }
    let mut buffer = [0; 65536];
    for part in expected.chunks(buffer.len()) {
        let slice = &mut buffer[..part.len()];
        if file.read_exact(slice).is_err() || slice != part {
            return false;
        }
    }
    matches!(file.read(&mut buffer[..1]), Ok(0))
}
#[test]
fn archive_verification_detects_same_size_changes_and_truncation() {
    let path = std::env::temp_dir().join(format!("winopt-package-test-{}.zip", std::process::id()));
    let mut data = vec![42u8; 65537];
    use std::io::Write;
    std::fs::File::create_new(&path)
        .unwrap()
        .write_all(&data)
        .unwrap();
    assert!(matches_archive(&path, &data));
    data[65536] = 0;
    assert!(!matches_archive(&path, &data));
    assert!(!matches_archive(&path, &data[..65536]));
    std::fs::remove_file(path).unwrap();
}
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let verify = match args.as_slice() {
        [] => false,
        [flag] if flag == "--verify" => true,
        [flag, path] if flag == "--verify-against" => {
            if !matches_archive(
                std::path::Path::new(path),
                include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip")),
            ) {
                std::process::exit(1)
            }
            true
        }
        _ => std::process::exit(2),
    };
    if let Err(e) = run(verify) {
        if !verify {
            dialog(&e, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
