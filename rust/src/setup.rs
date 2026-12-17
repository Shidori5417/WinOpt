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
fn main() {
    let verify = std::env::args_os().nth(1).is_some_and(|v| v == "--verify");
    if let Err(e) = run(verify) {
        if !verify {
            dialog(&e, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
