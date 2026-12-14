//! The child has an isolated LOCALAPPDATA and an empty PATH. No installed WinGet is used.
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[test]
fn cancel_after_first_package_and_verify_completed_work() {
    let root = std::env::temp_dir().join(format!(
        "winopt-queue-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&root).unwrap();
    let bin = root.join("Microsoft/WindowsApps");
    fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("winget.exe");
    assert!(
        Command::new("rustc")
            .arg("--edition=2024")
            .arg("tests/fixtures/queue_stub.rs")
            .arg("-o")
            .arg(&fake)
            .status()
            .unwrap()
            .success()
    );
    let cli = std::env::var_os("WINOPT_QUEUE_TEST_CLI")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_winopt-cli").into());
    for (op, verb) in [
        ("upgrade", "GÜNCELLENECEK"),
        ("install", "KURULACAK"),
        ("uninstall", "KALDIRILACAK"),
    ] {
        let root = root.join(op);
        let bin = root.join("Microsoft/WindowsApps");
        fs::create_dir_all(&bin).unwrap();
        fs::copy(&fake, bin.join("winget.exe")).unwrap();
        let make = || {
            let mut cmd = Command::new(&cli);
            cmd.env("LOCALAPPDATA", &root)
                .env("PATH", "")
                .env("ProgramData", &root)
                .env("TEMP", &root)
                .env("TMP", &root)
                .args([
                    "apps",
                    op,
                    "winget:Test.First",
                    "winget:Test.Second",
                    "--log-dir",
                ])
                .arg(&root);
            cmd
        };
        let dry = make()
            .args(["--dry-run", "--snapshot", "new"])
            .output()
            .unwrap();
        assert!(
            dry.status.success(),
            "{}",
            String::from_utf8_lossy(&dry.stderr)
        );
        let text = String::from_utf8(dry.stdout).unwrap();
        let hash = text
            .lines()
            .find_map(|s| s.strip_prefix("Önizleme özeti • "))
            .unwrap();
        assert_eq!(text.matches(verb).count(), 2);
        let mut child = make()
            .args(["--yes", "--snapshot", hash])
            .env("WINOPT_QUEUE_PIPE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !root.join("running").is_file() {
            assert!(
                start.elapsed() < Duration::from_secs(20) && child.try_wait().unwrap().is_none()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        child.stdin.take().unwrap().write_all(&[1]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        fs::write(root.join("release"), "").unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{stdout} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(stdout.contains("1 paket başlatılmadı"));
        assert!(String::from_utf8_lossy(&out.stderr).contains("WINOPT_STEP 0 2"));
        assert!(root.join("complete").exists() && !root.join("second").exists());
        let history = fs::read_to_string(root.join("history.jsonl")).unwrap();
        assert_eq!(history.lines().count(), 1);
        assert!(history.contains("Test.First") && history.contains("Done"));
        assert!(history.contains(op));
        // WinGet receives a console interrupt during the second package.
        // The first package still needs a fresh inventory and a journal entry.
        fs::remove_file(root.join("complete")).unwrap();
        let cancelled = make()
            .env("TEST_QUEUE_CANCEL_SECOND", "1")
            .args(["--yes", "--snapshot", hash])
            .output()
            .unwrap();
        assert_eq!(
            cancelled.status.code(),
            Some(130),
            "{}",
            String::from_utf8_lossy(&cancelled.stderr)
        );
        assert!(root.join("verified-after-cancel").is_file());
        let history = fs::read_to_string(root.join("history.jsonl")).unwrap();
        assert_eq!(history.lines().count(), 3);
        let last = history.lines().last().unwrap();
        assert!(last.contains("Test.Second") && last.contains("Cancelled"));
        fs::remove_file(root.join("complete")).unwrap();
        let failed = make()
            .env("TEST_QUEUE_EXPORT_FAIL", "1")
            .args(["--yes", "--snapshot", hash])
            .output()
            .unwrap();
        assert_eq!(failed.status.code(), Some(3));
        let report = Command::new(&cli)
            .args(["apps", "history", "--json", "--log-dir"])
            .arg(&root)
            .output()
            .unwrap();
        assert!(
            report.status.success(),
            "{}",
            String::from_utf8_lossy(&report.stderr)
        );
        let data: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
        let rows = data["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows.iter()
                .filter(|r| r["outcome"] == "Unverified" && r["verification"] == true)
                .count(),
            2
        );
        assert_eq!(
            rows.iter().filter(|r| r["outcome"] == "Cancelled").count(),
            1
        );
        assert!(rows.iter().all(|r| r.get("log").is_none()));
    }
    fs::remove_dir_all(root).unwrap();
}
