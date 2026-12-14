//! End-to-end registry writes only in a new, dedicated HKCU test key.
//! No real tweak, restore point, shared journal or shell notification is used.
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::PathBuf, process::Command};
use winreg::{RegKey, enums::*};

struct Sandbox {
    root: PathBuf,
    key: String,
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ =
            RegKey::predef(HKEY_CURRENT_USER).delete_subkey_with_flags(&self.key, KEY_WOW64_64KEY);
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Sandbox {
    fn open(&self) -> std::io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(&self.key, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY)
    }
    fn new() -> Self {
        // Parallel cases can observe the same Windows clock tick.
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = format!(
            "WinOpt-Journal-Test-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let key = format!(r"Software\{id}");
        let root = std::env::temp_dir().join(&id);
        assert_eq!(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(&key)
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        fs::create_dir(&root).unwrap();
        let fixture = Self { key, root };
        let catalog = fixture.root.join("catalogs");
        fs::create_dir(&catalog).unwrap();
        let action = |name: &str| json!({"type":"registry","path":format!(r"HKCU\{}",fixture.key),"name":name,"kind":"DWord","value":1});
        let data = json!({"id":"isolated","tweaks":[{"id":"test.multi","category":"test","title":"Yalıtılmış test","actions":[action("First"),action("Second"),action("Third")]}]});
        fs::write(catalog.join("isolated.json"), data.to_string()).unwrap();
        fixture
    }
    fn run(&self, args: &[&str], success: bool) -> String {
        let mut cmd = Command::new(
            std::env::var_os("WINOPT_JOURNAL_TEST_CLI")
                .unwrap_or_else(|| env!("CARGO_BIN_EXE_winopt-cli").into()),
        );
        cmd.args(args)
            .arg("--journal-dir")
            .arg(self.root.join("journals"));
        if args[0] == "apply" {
            cmd.arg("--catalog-dir")
                .arg(self.root.join("catalogs"))
                .args(["--only", "test.multi", "--no-restore-point"]);
        }
        let out = cmd.output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            out.status.success(),
            success,
            "{text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        text
    }
    fn items(&self) -> Vec<Value> {
        let r: Value = serde_json::from_str(&self.run(&["journals", "--json"], true)).unwrap();
        assert_eq!(r["errors"], json!([]));
        r["items"].as_array().unwrap().clone()
    }
}
fn token(text: &str) -> &str {
    text.lines()
        .find_map(|s| s.strip_prefix("Önizleme özeti • "))
        .unwrap()
}

#[test]
fn shared_missing_key_roundtrip_and_stale_approval() {
    let s = Sandbox::new();
    let preview = s.run(
        &["apply", "--review", "--dry-run", "--snapshot", "new"],
        true,
    );
    assert_eq!(s.open().unwrap_err().kind(), ErrorKind::NotFound);
    let (key, disposition) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(&s.key)
        .unwrap();
    assert!(matches!(disposition, REG_CREATED_NEW_KEY));
    s.run(&["apply", "--yes", "--snapshot", token(&preview)], false);
    assert_eq!(key.query_info().unwrap().values, 0);
    assert!(s.items().is_empty());
    drop(key);
    RegKey::predef(HKEY_CURRENT_USER)
        .delete_subkey(&s.key)
        .unwrap();
    s.run(&["apply", "--yes", "--snapshot", token(&preview)], true);
    let key = s.open().unwrap();
    for name in ["First", "Second", "Third"] {
        assert_eq!(key.get_value::<u32, _>(name).unwrap(), 1);
    }
    drop(key);
    let items = s.items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["count"], 3);
    assert_eq!(items[0]["unverified"], 0);
    let review = s.run(&["revert", "--dry-run", "--snapshot", "new"], true);
    assert!(review.contains("3 geri alınabilir"));
    s.run(&["revert", "--yes", "--snapshot", token(&review)], true);
    assert_eq!(s.open().unwrap_err().kind(), ErrorKind::NotFound);
    assert!(s.items().is_empty());
}

#[test]
fn interrupted_write_rechecks_each_value_and_preserves_unrelated_data() {
    let s = Sandbox::new();
    s.run(&["apply", "--yes"], true);
    let file = PathBuf::from(s.items()[0]["path"].as_str().unwrap());
    let mut j: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    // Model a journal persisted before the write or before verification.
    for entry in j["entries"].as_array_mut().unwrap() {
        entry["verified"] = json!(false);
    }
    fs::write(&file, j.to_string()).unwrap();
    let key = s.open().unwrap();
    key.delete_value("Third").unwrap();
    key.set_value("Second", &88u32).unwrap();
    key.set_value("Other", &99u32).unwrap();
    assert_eq!(s.items()[0]["unverified"], 3);
    let review = s.run(&["revert", "--dry-run", "--snapshot", "new"], true);
    assert!(
        review.contains("1 geri alınabilir")
            && review.contains("1 zaten eski değerinde")
            && review.contains("1 engelli")
    );
    s.run(&["revert", "--yes", "--snapshot", token(&review)], false);
    let items = s.items();
    assert_eq!(items[0]["completed"], 2);
    assert_eq!(items[0]["unverified"], 1);
    assert_eq!(
        key.get_raw_value("First").unwrap_err().kind(),
        ErrorKind::NotFound
    );
    assert_eq!(key.get_value::<u32, _>("Second").unwrap(), 88);
    key.set_value("Second", &1u32).unwrap();
    s.run(&["revert", "--yes"], true);
    assert!(s.items().is_empty());
    assert_eq!(key.query_info().unwrap().values, 1);
    assert_eq!(key.get_value::<u32, _>("Other").unwrap(), 99);
}
