use std::{env, fs, path::PathBuf, time::Duration};
fn main() {
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    let args: Vec<_> = env::args().skip(1).collect();
    match args[0].as_str() {
        "list" => println!(
            "Name Id Version Available Source\n--------------------------------------\nFirst Test.First 1 2 winget\nSecond Test.Second 1 2 winget"
        ),
        "export" => {
            let path = PathBuf::from(&args[2]);
            assert!(path.starts_with(&root));
            let done = root.join("complete").exists();
            let data = match (root.file_name().unwrap().to_str().unwrap(), done) {
                ("install", false) => r#"[]"#,
                ("install", true) => r#"[{"PackageIdentifier":"Test.First","Version":"1"}]"#,
                ("uninstall", true) => r#"[{"PackageIdentifier":"Test.Second","Version":"1"}]"#,
                ("upgrade", true) => {
                    r#"[{"PackageIdentifier":"Test.First","Version":"2"},{"PackageIdentifier":"Test.Second","Version":"1"}]"#
                }
                _ => {
                    r#"[{"PackageIdentifier":"Test.First","Version":"1"},{"PackageIdentifier":"Test.Second","Version":"1"}]"#
                }
            };
            fs::write(
                path,
                r#"{"Sources":[{"Packages":DATA}]}"#.replace("DATA", data),
            )
            .unwrap();
        }
        "install" | "uninstall" | "upgrade" if args[2] == "Test.First" => {
            fs::write(root.join("running"), "").unwrap();
            for _ in 0..400 {
                if root.join("release").is_file() {
                    fs::write(root.join("complete"), "").unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("release timeout");
        }
        "install" | "uninstall" | "upgrade" => fs::write(root.join("second"), "").unwrap(),
        _ => panic!("unexpected test operation"),
    }
}
