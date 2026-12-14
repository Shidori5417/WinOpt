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
mod upgrade_report;
mod upgrade_view;
mod version;
mod version_view;
#[cfg(feature = "image")]
mod visual_test;
mod wmi;
use std::process::Command;
fn main() {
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
    desktop::run(token);
    jobs::finish_overview();
}
