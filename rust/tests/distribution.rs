//! Verify the Windows binaries without installing or starting the desktop UI.
use std::{fs, os::windows::ffi::OsStrExt, path::Path, process::Command};
use windows_sys::Win32::UI::Shell::ExtractIconExW;

fn verify_icon(file: &Path) {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: The path is NUL-terminated. Index -1 and two null arrays count
    // the executable's icon groups without allocating HICON handles.
    let count = unsafe {
        ExtractIconExW(
            path.as_ptr(),
            -1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert_eq!(
        count,
        1,
        "Unexpected icon group count in {}",
        file.display()
    );
}

#[test]
fn native_executables_have_windows_icons() {
    verify_icon(Path::new(env!("CARGO_BIN_EXE_winopt")));
    verify_icon(Path::new(env!("CARGO_BIN_EXE_winopt-cli")));
    if let Some(zip) = std::env::var_os("WINOPT_VERIFY_PACKAGE") {
        let folder = Path::new(&zip).parent().unwrap().join("WinOpt");
        for name in ["winopt.exe", "winopt-cli.exe"] {
            verify_icon(&folder.join(name));
        }
    }
}

#[test]
fn missing_portable_catalogs_never_use_the_parent_or_current_directory() {
    let root = std::env::temp_dir().join(format!("WinOpt-İzole-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("WinOpt");
    fs::create_dir(&dir).unwrap();
    let exe = dir.join("winopt-cli.exe");
    fs::copy(env!("CARGO_BIN_EXE_winopt-cli"), &exe).unwrap();
    // A solution marker used to authorize arbitrary parent directories.
    fs::write(root.join("WinOpt.slnx"), b"").unwrap();
    let catalogs = root.join("catalogs");
    fs::create_dir(&catalogs).unwrap();
    fs::write(
        catalogs.join("ag.json"),
        include_bytes!("../../catalogs/ag.json"),
    )
    .unwrap();
    let run = || {
        Command::new(&exe)
            .current_dir(&root)
            .arg("validate")
            .output()
            .unwrap()
    };
    let missing = run();
    fs::rename(&catalogs, dir.join("catalogs")).unwrap();
    let bundled = run();
    fs::remove_dir_all(root).unwrap();
    assert!(!missing.status.success());
    assert!(
        bundled.status.success(),
        "{}",
        String::from_utf8_lossy(&bundled.stderr)
    );
}
