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
fn production_binaries_exclude_visual_test_harness() {
    let contains_ascii_or_utf16 = |bytes: &[u8], marker: &str| {
        let utf8 = marker.as_bytes();
        let utf16: Vec<u8> = marker.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.windows(utf8.len()).any(|w| w == utf8)
            || bytes.windows(utf16.len()).any(|w| w == utf16.as_slice())
    };
    let assert_no_visual_test = |path: &Path| {
        let bytes = fs::read(path).unwrap();
        for marker in ["WINOPT_VISUAL_TEST", "WINOPT_TEST_"] {
            assert!(
                !contains_ascii_or_utf16(&bytes, marker),
                "Visual test harness marker {marker} found in {}",
                path.display()
            );
        }
    };
    #[cfg(not(feature = "image"))]
    assert_no_visual_test(Path::new(env!("CARGO_BIN_EXE_winopt")));
    #[cfg(feature = "image")]
    {
        let bytes = fs::read(env!("CARGO_BIN_EXE_winopt")).unwrap();
        assert!(
            contains_ascii_or_utf16(&bytes, "WINOPT_VISUAL_TEST"),
            "Expected visual test harness marker when image/visual_test feature is enabled"
        );
    }
    assert_no_visual_test(Path::new(env!("CARGO_BIN_EXE_winopt-cli")));
    if let Some(zip) = std::env::var_os("WINOPT_VERIFY_PACKAGE") {
        let folder = Path::new(&zip).parent().unwrap().join("WinOpt");
        for name in ["winopt.exe", "winopt-cli.exe"] {
            assert_no_visual_test(&folder.join(name));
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
