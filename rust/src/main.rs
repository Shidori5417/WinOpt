#![windows_subsystem = "windows"]
mod chart;
mod desktop;
mod pages;
use std::process::Command;
fn main() {
    if std::env::args_os().len() > 1 {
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
    desktop::run()
}
