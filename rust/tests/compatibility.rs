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
    assert_eq!(fs::read_to_string(&path).unwrap(), record);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn invalid_filters_fail_before_any_change() {
    for args in [
        &["apply", "--dry-run", "--only", "not-a-tweak"][..],
        &["apply", "--dry-run", "--only", ","],
        &["storage", "--clean"],
        &["bench", "--rounds", "11"],
        &["path", "enable"],
    ] {
        assert!(!cli(args).status.success(), "{args:?}");
    }
}
