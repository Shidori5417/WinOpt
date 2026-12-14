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
