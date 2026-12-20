//! Exercise the packaged command boundary without applying anything to Windows.
use std::{
    fs,
    process::{Command, Output},
};
fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_winopt-cli"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn temporary_watch_stops_without_launching_or_changing_saved_profiles() {
    let root = std::env::temp_dir().join(format!(
        "winopt-once-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    let state = root.join("WinOpt");
    fs::create_dir_all(&state).unwrap();
    let profiles = state.join("game-profiles.json");
    fs::write(&profiles, b"[ ]").unwrap();
    let file = root.join("WinOpt Sample Game.exe");
    fs::write(&file, b"not an executable").unwrap();
    let path = file.to_str().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_winopt-cli"))
            .env("LOCALAPPDATA", &root)
            .arg("games")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        !run(&["--watch-once", path, "other", "--yes"])
            .status
            .success()
    );
    assert!(!run(&["--watch-once", path, "gaming"]).status.success());
    assert!(!state.join("game-watch.txt").exists());
    let (finished, deadline) = std::sync::mpsc::channel();
    let emergency_stop = state.join("game-watch.stop");
    let guard = std::thread::spawn(move || {
        if deadline
            .recv_timeout(std::time::Duration::from_secs(15))
            .is_err()
        {
            let _ = fs::write(emergency_stop, "");
            return false;
        }
        true
    });
    let started = run(&["--watch-once", path, "competitive", "--yes"]);
    let _ = finished.send(());
    assert!(
        guard.join().unwrap(),
        "watcher held the parent's output pipe open"
    );
    let second = run(&["--watch-once", path, "gaming", "--yes"]);
    let stop = run(&["--stop", "--yes"]);
    if !stop.status.success() {
        let _ = fs::write(state.join("game-watch.stop"), "");
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < until {
        if fs::read_to_string(state.join("game-watch.txt")).is_ok_and(|s| s.contains("sona erdi")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(
        started.status.success(),
        "{}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(String::from_utf8_lossy(&started.stdout).contains("competitive"));
    assert!(!second.status.success());
    assert!(stop.status.success());
    assert!(
        fs::read_to_string(state.join("game-watch.txt"))
            .unwrap()
            .contains("sona erdi")
    );
    assert_eq!(fs::read(profiles).unwrap(), b"[ ]");
    assert!(!state.join("game-sessions").exists());
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn frame_picker_only_returns_window_identities_and_rejects_stale_capture() {
    let list = cli(&["frames", "--json", "--processes"]);
    assert!(list.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&list.stdout).unwrap();
    let mut ids = std::collections::HashSet::new();
    for row in rows {
        let pid = row["pid"].as_u64().unwrap();
        assert!(pid > 0 && ids.insert(pid));
        assert!(row["started"].as_u64().unwrap() > 0);
        assert!(!row["name"].as_str().unwrap().contains(['/', '\\']));
        assert_eq!(row.as_object().unwrap().len(), 3);
    }
    let wrong = cli(&[
        "frames",
        "--json",
        "--capture",
        &std::process::id().to_string(),
        "--started",
        "1",
        "--yes",
    ]);
    assert!(!wrong.status.success());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("işlem değişti"));
}
#[test]
fn adapter_preview_only_warns_about_actual_property_changes() {
    let output = cli(&[
        "apply",
        "--catalog",
        "ag",
        "--only",
        "nic.powersaving.off,nic.interruptmoderation.off",
        "--dry-run",
        "--snapshot",
        "new",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan = String::from_utf8(output.stdout).unwrap();
    let changed = plan.lines().any(|line| line.starts_with("DEĞİŞECEK "));
    assert_eq!(
        plan.matches("Ağ kartı yeniden başlatılacak").count(),
        usize::from(changed)
    );
    assert!(!plan.contains("Ağ kartı yeniden başlatıldı"));
    assert!(plan.contains("Önizleme özeti"));
    let unrelated = cli(&["apply", "--only", "theme.dark", "--dry-run"]);
    assert!(unrelated.status.success());
    assert!(!String::from_utf8_lossy(&unrelated.stdout).contains("Ağ kartı yeniden başlatılacak"));
}
#[test]
fn legacy_history_merges_corrections_without_rewriting_or_leaking_paths() {
    let dir = std::env::temp_dir().join(format!(
        "winopt-history-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("history.jsonl");
    let event = |hour: u8, log: &str, verification: bool| {
        serde_json::json!({
        "time":format!("2026-12-12T{hour:02}:44:03.7245921+03:00"),"op":"upgrade","verification":verification,"key":"editör","package":"Sample.Editor",
        "source":"winget","outcome":if verification{"Unverified"}else{"Done"},"exitCode":"0x00000000","attempts":1,"seconds":2.4,"message":"İşlem", "log":log
    }).to_string()
    };
    let legacy = format!(
        "\u{feff}{}\r\n{}\r\nbad\n{}\r\n",
        event(10, "private-a", false),
        event(11, "private-b", false),
        event(12, "private-a", true)
    );
    fs::write(&path, &legacy).unwrap();
    let read = || {
        let out = cli(&[
            "apps",
            "history",
            "--log-dir",
            dir.to_str().unwrap(),
            "--json",
        ]);
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("private-"));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let result = read();
    assert_eq!(result["rows"].as_array().unwrap().len(), 2);
    assert_eq!(result["rows"][0]["outcome"], "Unverified");
    assert_eq!(result["rows"][1]["outcome"], "Done");
    assert_eq!(result["skipped"], 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
    let large = format!(
        "{}\n{}",
        "x".repeat(2 * 1024 * 1024),
        format!("{}\n", event(11, "private-c", false)).repeat(252)
    );
    fs::write(&path, large).unwrap();
    let result = read();
    assert_eq!(result["limited"], true);
    assert_eq!(result["rows"].as_array().unwrap().len(), 250);
    assert_eq!(result["skipped"], 0);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn legacy_option_order_never_promotes_a_value_to_a_command() {
    for (before, after) in [
        (
            vec![
                "--only",
                "theme.light",
                "--catalog",
                "kisisellestirme",
                "LIST",
            ],
            vec![
                "list",
                "--only",
                "theme.light",
                "--catalog",
                "kisisellestirme",
            ],
        ),
        (vec!["--profiles", "debloat"], vec!["debloat", "--profiles"]),
        (
            vec!["--dry-run", "--only", "theme.light", "apply"],
            vec!["apply", "--dry-run", "--only", "theme.light"],
        ),
    ] {
        let a = cli(&before);
        let b = cli(&after);
        assert!(
            a.status.success() && b.status.success(),
            "{}",
            String::from_utf8_lossy(&a.stderr)
        );
        assert_eq!(a.stdout, b.stdout);
    }
    for invalid in [
        vec!["--only", "apply"],
        vec!["--catalog", "--dry-run", "list"],
        vec!["--yes", "--journal", "revert"],
        vec!["--yes", "apps", "help"],
    ] {
        assert_eq!(cli(&invalid).status.code(), Some(64));
    }
}
#[test]
fn catalog_review_is_read_only_and_matches_apply() {
    let mut ready = false;
    for id in ["theme.dark", "theme.light"] {
        let review = cli(&[
            "apply",
            "--review",
            "--catalog",
            "kisisellestirme",
            "--only",
            id,
            "--dry-run",
            "--snapshot",
            "new",
        ]);
        let text = String::from_utf8(review.stdout).unwrap();
        if !review.status.success() {
            assert!(String::from_utf8_lossy(&review.stderr).contains("Uygulanacak değişiklik yok"));
            assert!(!text.contains("Önizleme özeti"));
            continue;
        }
        let hash = text
            .lines()
            .find_map(|l| l.strip_prefix("Önizleme özeti • "))
            .unwrap();
        assert!(text.contains("risk"));
        assert!(
            cli(&[
                "apply",
                "--catalog",
                "kisisellestirme",
                "--only",
                id,
                "--dry-run",
                "--snapshot",
                hash
            ])
            .status
            .success()
        );
        ready = true;
    }
    assert!(ready);
    assert!(
        !cli(&[
            "apply",
            "--review",
            "--only",
            "theme.dark",
            "--dry-run",
            "--yes"
        ])
        .status
        .success()
    );
}
#[test]
fn profile_review_uses_the_apply_snapshot_without_writing() {
    let mut ready = 0;
    for id in ["theme.dark", "theme.light"] {
        let output = cli(&["profiles", "review", "--only", id, "--snapshot", "new"]);
        let text = String::from_utf8(output.stdout).unwrap();
        if !output.status.success() {
            assert!(!text.contains("Önizleme özeti"));
            assert!(String::from_utf8_lossy(&output.stderr).contains("Uygulanacak değişiklik yok"));
            continue;
        }
        ready += 1;
        let hash = text
            .lines()
            .find_map(|line| line.strip_prefix("Önizleme özeti • "))
            .unwrap();
        assert_eq!(hash.len(), 64);
        assert!(text.contains("risk"));
        assert!(
            cli(&["apply", "--only", id, "--dry-run", "--snapshot", hash])
                .status
                .success()
        );
    }
    assert!(ready > 0);
    assert!(
        !cli(&[
            "profiles",
            "review",
            "--only",
            "theme.dark,theme.light",
            "--snapshot",
            "new"
        ])
        .status
        .success()
    );
}
#[test]
fn audit_json_matches_catalog_and_omits_raw_values() {
    let out = cli(&["audit", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rows = rows.as_object().unwrap();
    assert_eq!(rows.len(), 106);
    for (id, row) in rows {
        let total = row["total"].as_u64().unwrap();
        assert!(row["applied"].as_u64().unwrap() <= total, "{id}");
        assert!(row["admin"].is_boolean());
        assert!(row["error"].is_null() || (total == 0 && row["error"].is_string()));
        assert_eq!(row.as_object().unwrap().len(), 4);
    }
    let out = cli(&[
        "audit",
        "--json",
        "--catalog",
        "kisisellestirme",
        "--only",
        "theme.dark",
    ]);
    assert!(out.status.success());
    let single: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(single.as_object().unwrap().len(), 1);
    assert!(single.get("theme.dark").is_some());
}
#[test]
fn overview_counts_the_bundled_catalogs_without_applying() {
    let out = cli(&["overview", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let counts: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut total = 0;
    for key in [
        "gaming",
        "performans",
        "kisisellestirme",
        "ag",
        "gizlilik",
        "guc",
    ] {
        let read = |field: &str| counts[key][field].as_u64().unwrap();
        assert!(read("matched") <= read("applicable") && read("applicable") <= read("tweaks"));
        assert!(read("errors") + read("recommended") <= read("tweaks"));
        total += read("tweaks");
    }
    assert_eq!(total, 106);
    assert!(!cli(&["overview", "--json", "--yes"]).status.success());
}
#[test]
fn gpu_preview_tracks_the_exe_and_combines_with_gaming_without_running_it() {
    let dir = std::env::temp_dir().join(format!(
        "WinOpt-gpu-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("Örnek oyun, test.exe");
    std::fs::write(&file, b"fixture").unwrap();
    let path = file.to_str().unwrap();
    let data = cli(&["audit", "--catalog", "gaming", "--game-exe", path, "--json"]);
    assert!(
        data.status.success(),
        "{}",
        String::from_utf8_lossy(&data.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&data.stdout).unwrap();
    assert_eq!(rows.as_object().unwrap().len(), 7);
    assert_eq!(rows["gaming.gpu.0"]["applied"], 1);
    assert_eq!(rows["gaming.gpu.2"]["applied"], 0);
    let apply = |ids: &str, token: &str| {
        cli(&[
            "apply",
            "--catalog",
            "gaming",
            "--game-exe",
            path,
            "--only",
            ids,
            "--dry-run",
            "--snapshot",
            token,
        ])
    };
    let ids = "gaming.gpu.2,gaming.mode.on";
    let out = apply(ids, "new");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("Yüksek performans") && text.contains("gaming.mode.on"));
    assert!(!text.contains("observed"));
    let key = text
        .lines()
        .find_map(|s| s.strip_prefix("Önizleme özeti • "))
        .unwrap();
    assert!(apply(ids, key).status.success());
    assert!(!apply("gaming.gpu.1,gaming.gpu.2", "new").status.success());
    assert!(!apply("gaming.gpu.1,gaming.mode.on", key).status.success());
    let library = cli(&[
        "games",
        "--gpu",
        path,
        "2",
        "--dry-run",
        "--snapshot",
        "new",
    ]);
    assert!(library.status.success());
    assert!(String::from_utf8_lossy(&library.stdout).contains("Önizleme özeti"));
    std::fs::write(&file, b"updated fixture").unwrap();
    assert!(!apply(ids, key).status.success());
    std::fs::remove_file(&file).unwrap();
    assert!(!apply(ids, "new").status.success());
    std::fs::remove_dir(&dir).unwrap();
}
#[test]
fn smart_scan_accounts_for_the_entire_game_preset() {
    let out = cli(&["analysis", "oyun", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["key"], "oyun");
    let count = ["active", "unsupported", "failed", "skipped"]
        .iter()
        .map(|k| data[*k].as_u64().unwrap())
        .sum::<u64>();
    let pending = data["pending"].as_array().unwrap();
    assert_eq!(count + pending.len() as u64, 3);
    assert!(!data["summary"].as_array().unwrap().is_empty());
    let quick = cli(&["analysis", "oyun", "--brief", "--json"]);
    assert!(
        quick.status.success(),
        "{}",
        String::from_utf8_lossy(&quick.stderr)
    );
    let mut expected = data;
    expected["summary"] = serde_json::json!([]);
    let mut actual: serde_json::Value = serde_json::from_slice(&quick.stdout).unwrap();
    for report in [&mut actual, &mut expected] {
        assert_eq!(
            report["skipped"].as_u64().unwrap(),
            report["skipped_admin"].as_u64().unwrap() + report["skipped_risk"].as_u64().unwrap()
        );
        assert!(report["reason"].as_str().unwrap().contains("seçtiniz"));
        chrono::NaiveDateTime::parse_from_str(
            report["sampled_at"].as_str().unwrap(),
            "%d.%m.%Y %H:%M:%S",
        )
        .unwrap();
        report.as_object_mut().unwrap().remove("sampled_at");
    }
    assert_eq!(actual, expected);
    for args in [
        &["analysis", "oyun", "--brief"][..],
        &["analysis", "unknown", "--brief", "--json"],
        &["analysis", "oyun", "--brief", "--brief", "--json"],
    ] {
        assert!(!cli(args).status.success());
    }
    assert!(!cli(&["analysis", "unknown", "--json"]).status.success());
}
#[test]
fn driver_inventory_keeps_distinct_records_and_rejects_ambiguous_reads() {
    let out = cli(&["drivers", "--json"]);
    assert!(out.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let mut unique = std::collections::HashSet::new();
    let mut seen_system = false;
    for row in rows {
        assert!(
            row["name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty())
        );
        let inf = row["inf"].as_str().unwrap().to_ascii_lowercase();
        let oem = inf
            .strip_prefix("oem")
            .and_then(|s| s.strip_suffix(".inf"))
            .is_some_and(|s| s.parse::<u32>().is_ok());
        assert!(!seen_system || !oem);
        seen_system |= !oem;
        assert!(unique.insert(row.to_string()));
    }
    assert!(
        !cli(&["drivers", "--cached", "--json", "--yes"])
            .status
            .success()
    );
}
#[test]
fn startup_filters_preserve_permissions() {
    let list = |args: &[&str]| {
        let out = cli(args);
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let all = list(&["startup"]);
    let editable = list(&["startup", "--editable"]);
    for line in all.lines().filter(|s| s.contains("• Tüm kullanıcılar")) {
        assert!(line.ends_with("Yalnızca görüntüleme"));
    }
    assert_eq!(
        editable.lines().collect::<Vec<_>>(),
        all.lines()
            .filter(|s| s.ends_with("• Düzenlenebilir"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn sensors_report_missing_readings_explicitly() {
    let out = cli(&["sensor-data"]);
    assert!(out.status.success());
    let row: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for key in ["gpu", "gpuTemp", "cpuTemp"] {
        let v = row.get(key).unwrap();
        assert!(v.is_null() || v.is_number());
    }
}

#[test]
fn frame_and_profile_round_trip_in_isolated_user_folder() {
    let dir = std::env::temp_dir().join(format!(
        "winopt-report-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_winopt-cli"))
            .args(args)
            .env("LOCALAPPDATA", &dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?} {output:?}");
        output.stdout
    };
    let file = dir.join("örnek oyun.csv");
    let path = file.to_str().unwrap();
    for ms in [10, 20] {
        fs::write(
            &file,
            format!(
                "Application,FrameTime\n{}",
                format!("test.exe,{ms}\n").repeat(200)
            ),
        )
        .unwrap();
        run(&["frames", "--json", "--import", path]);
    }
    let data: serde_json::Value =
        serde_json::from_slice(&run(&["frames", "--json", "--history"])).unwrap();
    assert_eq!(data.as_array().unwrap().len(), 2);
    assert_eq!(data[0]["Metrics"]["Peaks"].as_array().unwrap().len(), 60);
    assert_eq!(data[0]["Metrics"]["Fps"].as_f64(), Some(50.));
    run(&["frames", "--compare", "1,2"]);
    let profile = dir.join("seçim.json");
    let path = profile.to_str().unwrap();
    run(&["profiles", "export", path, "--only", "gaming.mode.on"]);
    let selected: Vec<String> =
        serde_json::from_slice(&run(&["profiles", "inspect", path])).unwrap();
    assert_eq!(selected, ["gaming.mode.on"]);
    fs::write(&profile, r#"["invalid-id"]"#).unwrap();
    assert!(!cli(&["profiles", "inspect", path]).status.success());
    let map: Vec<serde_json::Value> =
        serde_json::from_slice(&run(&["storage", "--map", dir.to_str().unwrap(), "--json"]))
            .unwrap();
    assert!(
        map.iter()
            .any(|e| e["name"] == "WinOpt" && e["directory"] == true)
    );
    assert!(
        map.iter()
            .any(|e| e["name"] == "seçim.json" && e["directory"] == false)
    );
    fs::remove_dir_all(dir).unwrap();
}
#[test]
#[ignore = "15-second sampling and process cancellation in a temporary user folder"]
fn lab_measurement_and_cancellation_preserve_legacy_history() {
    let root = std::env::temp_dir().join(format!("winopt-lab-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("WinOpt");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("measurements.json");
    let old = serde_json::json!({"Time":"2026-01-02T12:10:20+03:00","Cpu":25.0,"Range":2.0,"Ram":6.0,"Total":16.0,"Free":50.0});
    let data = format!(
        "\u{feff}{}",
        serde_json::to_string(&vec![old.clone(); 20]).unwrap()
    );
    fs::write(&path, &data).unwrap();
    let cmd = |action: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_winopt-cli"));
        c.env("LOCALAPPDATA", &root).args(["lab", action, "--json"]);
        c
    };
    let mut child = cmd("baseline").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(850));
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), data);
    let run = cmd("baseline").output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(rows.len(), 20);
    assert_eq!(rows[1], old);
    assert_ne!(rows[0]["Time"], old["Time"]);
    assert!(rows[0]["Total"].as_f64().unwrap() > 0.);
    assert_eq!(run.stdout, cmd("history").output().unwrap().stdout);
    fs::write(&path, "bad json").unwrap();
    assert!(!cmd("history").output().unwrap().status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), "bad json");
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn storage_json_groups_by_content_without_exporting() {
    let run = |args: &[&str]| {
        let result = cli(args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    let dir = std::env::temp_dir().join(format!("winopt-review-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.to_str().unwrap();
    for (file, bytes) in [
        ("belge.txt", "1234"),
        ("kopya.zip", "1234"),
        ("üç.txt", "1235"),
        ("a.png", "abcdef"),
    ] {
        fs::write(dir.join(file), bytes).unwrap();
    }
    let report = |option: &str| {
        serde_json::from_slice::<serde_json::Value>(&run(&["storage", option, path, "--json"]))
            .unwrap()
    };
    let list = report("--large");
    assert_eq!(list["files"][0]["bytes"], 6);
    assert_eq!(list["files"][0]["category"], "image");
    let duplicates = report("--duplicates");
    for mode in ["--large", "--duplicates", "--map"] {
        let limited: serde_json::Value =
            serde_json::from_slice(&run(&["storage", mode, path, "--min-mib", "1", "--json"]))
                .unwrap();
        assert!(
            limited
                .get("files")
                .unwrap_or(&limited)
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            !cli(&["storage", mode, path, "--min-mib", "18446744073709551615"])
                .status
                .success()
        );
    }
    let rows = duplicates["files"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r["group"] == 1 && !r["path"].as_str().unwrap().ends_with("üç.txt"))
    );
    assert!(rows[0]["modified"].as_u64() >= rows[1]["modified"].as_u64());
    let out = dir.join("output.csv");
    assert!(
        !cli(&[
            "storage",
            "--duplicates",
            path,
            "--json",
            "--export",
            out.to_str().unwrap()
        ])
        .status
        .success()
    );
    assert!(!out.exists());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn native_service_filter_and_details() {
    let result = cli(&["services", "--details", "--only", "rPcSs"]);
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(text.lines().filter(|line| line.contains('•')).count(), 1);
    assert!(text.to_lowercase().contains("rpcss"));
    assert!(text.contains("Komut"));
    assert!(text.contains("Gereken servisler"));
    assert!(text.contains("Bu servise bağlı olanlar"));
    assert!(text.contains("Yalnızca görüntüleme"));
}

#[test]
fn tcp_inventory_finds_own_loopback_without_sending_data() {
    use std::net::{TcpListener, TcpStream};
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dest = server.local_addr().unwrap();
    let client = TcpStream::connect(dest).unwrap();
    let (_peer, source) = server.accept().unwrap();
    assert_eq!(client.local_addr().unwrap(), source);
    let out = cli(&["traffic"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let found = String::from_utf8(out.stdout).unwrap().lines().any(|l| {
        let mut fields = l.split('•').map(str::trim);
        fields.next().and_then(|s| s.parse::<u32>().ok()) == Some(std::process::id())
            && fields.next().and_then(|s| s.parse::<u16>().ok()) == Some(source.port())
            && fields.next() == Some("127.0.0.1")
            && fields.next().and_then(|s| s.parse::<u16>().ok()) == Some(dest.port())
    });
    assert!(found, "Yerel bağlantı, port veya PID eşleşmedi.");
}

#[test]
fn bundled_catalogs_match_103() {
    let output = cli(&["validate"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = [
        ("ag", 11, 50),
        ("gaming", 4, 5),
        ("gizlilik", 31, 47),
        ("guc", 31, 31),
        ("kisisellestirme", 25, 33),
        ("performans", 4, 4),
    ];
    let text = String::from_utf8(output.stdout).unwrap();
    for (id, count, actions) in expected {
        assert!(text.contains(&format!(
            "{id}: {count} ayar, {actions} eylem - geçerli\r\n"
        )));
        let list = cli(&["list", "--catalog", id]);
        assert!(list.status.success());
        assert_eq!(
            String::from_utf8(list.stdout)
                .unwrap()
                .lines()
                .filter(|s| s
                    .split_whitespace()
                    .any(|w| matches!(w, "[G]" | "[O]" | "[D]")))
                .count(),
            count
        );
    }
}
#[test]
fn backup_list_and_comparison_accept_legacy_files() {
    let root = std::env::temp_dir().join(format!(
        "winopt-backup-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_winopt-cli"))
            .env("LOCALAPPDATA", &root)
            .args(args)
            .output()
            .unwrap()
    };
    let json = |args: &[&str]| {
        let out = run(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let list = ["profiles", "backups", "--json"];
    assert_eq!(json(&list)["items"], serde_json::json!([]));
    assert!(run(&["profiles", "backup"]).status.success());
    let rows = json(&list);
    let path = std::path::PathBuf::from(rows["items"][0]["path"].as_str().unwrap());
    assert!(path.starts_with(&root));
    let original = fs::read(&path).unwrap();
    let mut data = serde_json::from_slice::<serde_json::Value>(&original).unwrap();
    let count = data["Values"].as_object().unwrap().len();
    assert!(count > 0);
    assert_eq!(rows["items"][0]["count"], count);
    let test = path.with_file_name("Örnek.json");
    data["Time"] = serde_json::json!("2022-01-09T10:15:14.1234567+03:00");
    fs::write(&test, format!("\u{feff}{data}")).unwrap();
    let diff = json(&["profiles", "diff", test.to_str().unwrap(), "--json"]);
    assert_eq!(diff["total"], count);
    assert_eq!(diff["changes"], serde_json::json!([]));
    assert_eq!(diff["digest"].as_str().unwrap().len(), 64);
    assert_eq!(json(&list)["items"].as_array().unwrap().len(), 2);
    assert_eq!(diff["notices"], serde_json::json!([]));
    for name in ["MouseSpeed", "InitialKeyboardIndicators"] {
        let (_, v) = data["Values"]
            .as_object_mut()
            .unwrap()
            .iter_mut()
            .find(|(k, _)| k.ends_with(name))
            .unwrap();
        let new_value = if v["value"] == "0" { "1" } else { "0" };
        *v = serde_json::json!({"keyExisted":true,"exists":true,"kind":"String","value":new_value});
    }
    fs::write(&test, data.to_string()).unwrap();
    let changed = json(&["profiles", "diff", test.to_str().unwrap(), "--json"]);
    assert_eq!(changed["changes"].as_array().unwrap().len(), 2);
    assert_eq!(changed["notices"].as_array().unwrap().len(), 2);
    assert!(changed["notices"][0].as_str().unwrap().contains("Fare"));
    assert!(changed["notices"][1].as_str().unwrap().contains("yeniden"));
    assert_eq!(
        json(&["profiles", "diff", path.to_str().unwrap(), "--json"])["changes"],
        serde_json::json!([])
    );
    fs::write(&test, "{").unwrap();
    assert_eq!(json(&list)["skipped"], 1);
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::remove_file(test).unwrap();
    fs::remove_file(&path).unwrap();
    fs::remove_dir(path.parent().unwrap()).unwrap();
    fs::remove_dir(root.join("WinOpt")).unwrap();
    fs::remove_dir(root).unwrap();
}
#[test]
fn installed_inventory_uses_the_same_ids_as_text_and_never_removes_in_preview() {
    let output = cli(&["apps", "installed", "--json", "--size"]);
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let items = report["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(
        items
            .windows(2)
            .all(|w| w[0]["bytes"].as_u64() >= w[1]["bytes"].as_u64())
    );
    let text = cli(&["apps", "installed"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    let ids: std::collections::HashSet<_> = text
        .lines()
        .filter_map(|s| s.split_once(" • ").map(|(id, _)| id))
        .collect();
    assert!(
        items
            .iter()
            .all(|r| ids.contains(r["id"].as_str().unwrap()))
    );
    assert!(
        !cli(&[
            "apps",
            "remove-installed",
            "000000000000000000000000",
            "--dry-run"
        ])
        .status
        .success()
    );
    if let Some(item) = items.iter().find(|r| r["removable"] == false) {
        assert!(
            !cli(&[
                "apps",
                "remove-installed",
                item["id"].as_str().unwrap(),
                "--dry-run"
            ])
            .status
            .success()
        );
    }
    if report["warnings"].as_array().unwrap().is_empty()
        && let Some(item) = items.iter().find(|r| r["removable"] == true)
    {
        let out = cli(&[
            "apps",
            "remove-installed",
            item["id"].as_str().unwrap(),
            "--dry-run",
        ]);
        assert!(out.status.success());
        let summary = String::from_utf8(out.stdout).unwrap();
        assert!(
            summary.contains(item["key"].as_str().unwrap())
                && summary.contains("Geri alma desteklenmez")
        );
    }
}
#[test]
fn security_returns_independent_read_only_results() {
    let out = cli(&["security", "--json"]);
    assert!(out.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    for name in [
        "Defender",
        "Güvenli Önyükleme",
        "Güvenilir Platform Modülü",
        "Güvenlik duvarı",
    ] {
        assert!(
            rows.iter()
                .any(|row| row["name"].as_str().unwrap().starts_with(name))
        );
    }
    for row in rows {
        match row["enabled"].as_bool() {
            Some(true) => assert_eq!(row["state"], "Etkin"),
            Some(false) => assert_eq!(row["state"], "Devre dışı"),
            None => assert!(!matches!(
                row["state"].as_str(),
                Some("Etkin" | "Devre dışı")
            )),
        }
    }
    assert!(!cli(&["security", "--yes"]).status.success());
}
#[test]
fn power_report_and_snapshot_validation_are_read_only() {
    let out = cli(&["battery", "--json"]);
    assert!(out.status.success());
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(data["plan"]["Ok"].is_string());
    assert_eq!(data["settings"]["Ok"].as_array().unwrap().len(), 6);
    let key = |args: &[&str]| {
        let out = cli(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("Önizleme özeti • "))
            .unwrap()
            .to_owned()
    };
    let id = "power.display.ac.15";
    let args = |name, hash| ["apply", "--only", name, "--dry-run", "--snapshot", hash];
    let snapshot = key(&args(id, "new"));
    assert_eq!(snapshot.len(), 64);
    assert_eq!(
        snapshot,
        key(&["profiles", "preview", "--only", id, "--snapshot", "new"])
    );
    assert!(cli(&args(id, &snapshot)).status.success());
    let changed = cli(&args("power.display.ac.5", &snapshot));
    assert!(!changed.status.success());
    assert!(String::from_utf8_lossy(&changed.stderr).contains("Önizlemeden sonra"));
    assert!(!cli(&args(id, "invalid")).status.success());
}
#[test]
fn transfer_rechecks_file_bytes_and_scope_without_running_winget() {
    let path = std::env::temp_dir().join(format!(
        "Örnek liste {}-{}.json",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let original = "\u{feff}{\"format\":\"winopt-appset/1\",\"apps\":[],\"packages\":[]}";
    let mut file = fs::File::create_new(&path).unwrap();
    std::io::Write::write_all(&mut file, original.as_bytes()).unwrap();
    drop(file);
    let preview = |scope: &str, hash: &str| {
        cli(&[
            "apps",
            "import",
            "-i",
            path.to_str().unwrap(),
            "--scope",
            scope,
            "--dry-run",
            "--snapshot",
            hash,
        ])
    };
    let out = preview("user", "new");
    assert!(out.status.success());
    let summary = String::from_utf8(out.stdout).unwrap();
    let hash = summary
        .lines()
        .find_map(|line| line.strip_prefix("Önizleme özeti • "))
        .unwrap();
    assert!(preview("user", hash).status.success());
    assert!(!preview("machine", hash).status.success());
    fs::write(&path, format!("{original} ")).unwrap();
    let stale = preview("user", hash);
    fs::remove_file(&path).unwrap();
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Tekrar önizleyin"));
}
#[test]
fn startup_and_service_previews_are_stable_and_target_bound() {
    for cmd in ["startup", "services"] {
        let result = cli(&[cmd, "--json"]);
        assert!(result.status.success());
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&result.stdout).unwrap();
        assert!(
            rows.iter()
                .filter(|r| r["name"] == "RpcSs" || r["name"] == "WinDefend")
                .all(|r| r["editable"] == false)
        );
        let Some(row) = rows.iter().find(|r| r["editable"] == true) else {
            continue;
        };
        let name = row["name"].as_str().unwrap();
        let enable = if cmd == "services" {
            "--manual"
        } else {
            "--enable"
        };
        let (action, other) = if row["mode"] == "Devre dışı" {
            (enable, "--disable")
        } else {
            ("--disable", enable)
        };
        let dry = |flag: &str, hash: &str| cli(&[cmd, flag, name, "--dry-run", "--snapshot", hash]);
        if cmd == "services" {
            let delayed = dry("--delayed-auto", "new");
            assert!(delayed.status.success());
            let text = String::from_utf8(delayed.stdout).unwrap();
            assert!(text.contains("→ Otomatik (gecikmeli)"));
            let digest = text
                .lines()
                .find_map(|line| line.strip_prefix("Önizleme özeti • "))
                .unwrap();
            assert!(!dry("--auto", digest).status.success());
        } else {
            assert!(!dry("--delayed-auto", "new").status.success());
        }
        let initial = dry(action, "new");
        assert!(
            initial.status.success(),
            "{}",
            String::from_utf8_lossy(&initial.stderr)
        );
        let text = String::from_utf8(initial.stdout).unwrap();
        let hash = text
            .lines()
            .find_map(|s| s.strip_prefix("Önizleme özeti • "))
            .unwrap();
        assert!(dry(action, hash).status.success());
        assert!(!dry(other, hash).status.success());
        assert!(!dry(action, "bad").status.success());
    }
}
#[test]
fn debloat_profile_preview_is_bound_to_selection() {
    let dry = |profile: &str, key: &str| {
        cli(&[
            "debloat",
            "--profile",
            profile,
            "--remove",
            "--dry-run",
            "--snapshot",
            key,
        ])
    };
    let result = dry("light", "new");
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    let key = text
        .lines()
        .find_map(|s| s.strip_prefix("Önizleme özeti • "))
        .unwrap();
    assert!(dry("light", key).status.success());
    assert!(!dry("gaming", key).status.success());
}
#[test]
fn legacy_journal_preview_is_read_only() {
    let dir = std::env::temp_dir().join(format!(
        "winopt-journal-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("örnek 1.json");
    let record = r#"{"format":1,"createdAt":"2026-12-12T10:00:00+03:00","label":"test","windowsBuild":"26100","user":"test","entries":[{"tweakId":"örnek","key":"test-1","label":"Deneme","refresh":"none","action":{"type":"registry","path":"HKCU\\Software\\WinOptTest","name":"Example","kind":"DWord","value":1},"before":{"keyExisted":false,"exists":false},"verified":true,"appliedAt":"2026-12-12T10:00:00+03:00"}],"revertedEntries":[]}"#;
    fs::write(&path, record).unwrap();
    let out = cli(&["revert", "--journal", path.to_str().unwrap(), "--dry-run"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("örnek • Deneme"));
    let bad = dir.join("broken.json");
    fs::write(&bad, "{").unwrap();
    let out = cli(&["journals", "--json", "--journal-dir", dir.to_str().unwrap()]);
    assert!(out.status.success());
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["errors"].as_array().unwrap().len(), 1);
    let item = &report["items"][0];
    assert_eq!(item["groups"][0]["title"], "Deneme");
    assert_eq!(item["admin"], false);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("keyExisted"));
    let key = item["digest"].as_str().unwrap();
    let file = path.to_str().unwrap();
    let args = ["revert", "--dry-run", "--journal", file, "--expected", key];
    assert!(cli(&args).status.success());
    let single = cli(&["journals", "--json", "--journal", file]);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&single.stdout).unwrap()["items"][0],
        *item
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), record);
    let mut legacy: serde_json::Value = serde_json::from_str(record).unwrap();
    legacy["user"] = serde_json::json!(std::env::var("USERNAME").unwrap());
    legacy["entries"][0]["action"]["path"] =
        serde_json::json!(format!(r"HKCU\Software\WinOptTest-{}", std::process::id()));
    let legacy = format!("\u{feff}{legacy}");
    fs::write(&path, &legacy).unwrap();
    let check = cli(&[
        "revert",
        "--journal",
        file,
        "--dry-run",
        "--snapshot",
        "new",
    ]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let output = String::from_utf8(check.stdout).unwrap();
    assert!(output.contains("1 zaten eski değerinde"), "{output}");
    assert!(!output.contains("HKCU"));
    assert!(!output.contains("keyExisted"));
    assert_eq!(
        output
            .lines()
            .find_map(|s| s.strip_prefix("Önizleme özeti • "))
            .unwrap()
            .len(),
        64
    );
    assert!(
        !cli(&["revert", "--journal", file, "--yes", "--snapshot", "new"])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
    fs::write(&path, record.replace("Deneme", "Başka")).unwrap();
    assert!(!cli(&args).status.success());
    fs::remove_file(bad).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn cleanup_selection_pipe_fails_closed_and_scan_is_read_only() {
    use std::{io::Write, process::Stdio};
    let before = cli(&["storage", "--history"]);
    let scan = cli(&["storage", "--json", "--days", "14"]);
    assert!(scan.status.success());
    let report: serde_json::Value = serde_json::from_slice(&scan.stdout).unwrap();
    assert!(report["volumes"].is_array() && report["skipped"].is_u64());
    let rows = report["files"].as_array().unwrap();
    assert!(
        rows.iter()
            .all(|row| row["id"].as_str().unwrap().len() == 24 && row["enabled"].is_boolean())
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_winopt-cli"))
        .args([
            "storage",
            "--clean",
            "--dry-run",
            "--only",
            "-",
            "--snapshot",
            "new",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let ids = (0..1500)
        .map(|n| format!("{n:024x}"))
        .collect::<Vec<_>>()
        .join(",");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(ids.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Yeniden tarayın"));
    assert!(before.status.success());
    assert_eq!(before.stdout, cli(&["storage", "--history"]).stdout);
}
#[test]
fn debloat_catalog_and_edited_profile_roundtrip() {
    let read = |args: &[&str]| {
        let out = cli(args);
        assert!(out.status.success());
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let history = read(&["debloat", "--history", "--json"]);
    assert!(history["records"].is_array() && history["skipped"].is_u64());
    let catalog = read(&["debloat", "--json"]);
    let rows = catalog.as_array().unwrap();
    for row in rows {
        assert!(
            row["name"].is_string() && row["version"].is_string() && row["removable"].is_boolean()
        );
    }
    if let Some(row) = rows.iter().find(|r| r["removable"] == true) {
        let name = row["name"].as_str().unwrap();
        let dry = |source: &str, key: &str| {
            cli(&[
                "debloat",
                "--only",
                name,
                "--remove",
                "--dry-run",
                "--source",
                source,
                "--snapshot",
                key,
            ])
        };
        let initial = dry("gaming", "new");
        assert!(initial.status.success());
        let text = String::from_utf8(initial.stdout).unwrap();
        let key = text
            .lines()
            .find_map(|s| s.strip_prefix("Önizleme özeti • "))
            .unwrap();
        assert!(text.contains(name));
        assert!(dry("gaming", key).status.success());
        assert!(!dry("light", key).status.success());
    }
    assert_eq!(history, read(&["debloat", "--history", "--json"]));
}
#[test]
fn debloat_profiles_are_read_only_and_history_is_unchanged() {
    let run = |args: &[&str]| {
        let out = cli(args);
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let history = run(&["debloat", "--history"]);
    let profiles = run(&["debloat", "--profiles"]);
    assert!(!profiles.trim().is_empty());
    for row in profiles.lines() {
        let name = row.split_once(" • ").unwrap().0;
        let preview = run(&["debloat", "--profile", name, "--remove", "--dry-run"]);
        assert!(preview.contains("Salt okunur önizleme"));
        assert!(!preview.contains("Kaldırıldı •"));
        assert!(!preview.contains("Korumalı veya kullanılamıyor"));
    }
    assert!(history == run(&["debloat", "--history"]));
}

#[test]
fn health_report_is_complete_or_unscored() {
    let out = cli(&["health", "--json", "--days", "7"]);
    assert!(out.status.success());
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let events = report["events"].as_array().unwrap();
    assert_eq!(report["days"], 7);
    assert!(events.len() <= 2000);
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0]["time"].as_str() >= pair[1]["time"].as_str())
    );
    assert!(!report["overview"].as_array().unwrap().is_empty());
    let complete = report["errors"].as_array().unwrap().is_empty() && report["truncated"] == false;
    assert_eq!(report["score"].as_u64().is_some_and(|v| v <= 100), complete);
}

#[test]
fn invalid_filters_fail_before_any_change() {
    for args in [
        &["apply", "--dry-run", "--only", "not-a-tweak"][..],
        &["apply", "--dry-run", "--only", ","],
        &["storage", "--clean"],
        &["bench", "--rounds", "11"],
        &["path", "enable"],
        &["health", "--json", "--filter", "critical"],
        &["debloat", "--profile", "gaming", "--remove"],
        &[
            "drivers",
            "--install",
            "00000000-0000-0000-0000-000000000000:1",
        ],
    ] {
        assert!(!cli(args).status.success(), "{args:?}");
    }
}
