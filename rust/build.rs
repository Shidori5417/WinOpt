use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/WinOpt.ico");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let mut bins = vec![("winopt", "WinOpt Desktop"), ("winopt-cli", "WinOpt CLI")];
    if env::var_os("CARGO_FEATURE_INSTALLER").is_some() {
        bins.push(("winopt-setup", "WinOpt Setup"));
        println!("cargo:rerun-if-env-changed=WINOPT_SETUP_ZIP");
        println!("cargo:rerun-if-changed=assets/setup.manifest");
        let payload = out.join("payload.zip");
        if let Some(zip) = env::var_os("WINOPT_SETUP_ZIP") {
            println!("cargo:rerun-if-changed={}", PathBuf::from(&zip).display());
            fs::copy(zip, payload).unwrap();
        } else {
            // Allow all-feature linting without recursively building the distribution.
            fs::write(payload, []).unwrap();
        }
        fs::create_dir_all(out.join("assets")).unwrap();
        fs::copy("assets/setup.manifest", out.join("assets/setup.manifest")).unwrap();
    }
    for (bin, description) in bins {
        let manifest = if bin == "winopt-setup" {
            r#"1 24 "assets/setup.manifest""#
        } else {
            ""
        };
        let rc = out.join(format!("{bin}.rc"));
        fs::write(
            &rc,
            format!(
                r#"
{manifest}
1 ICON "assets/WinOpt.ico"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "{description}\0"
            VALUE "ProductName", "WinOpt Rust\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "ProductVersion", "{version}\0"
            VALUE "OriginalFilename", "{bin}.exe\0"
            VALUE "InternalName", "{bin}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
            ),
        )
        .unwrap();
        if env::var("HOST").unwrap().ends_with("windows-gnu")
            && env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu"
        {
            // The generated RC has no macros or headers. MinGW binutils
            // alone suffices. Pass only fixed filenames to the preprocessor.
            fs::create_dir_all(out.join("assets")).unwrap();
            fs::copy("assets/WinOpt.ico", out.join("assets/WinOpt.ico")).unwrap();
            let obj = format!("{bin}.o");
            let status = std::process::Command::new("windres.exe")
                .current_dir(&out)
                .args([
                    "--preprocessor=type",
                    "-i",
                    &format!("{bin}.rc"),
                    "-O",
                    "coff",
                    "-o",
                    &obj,
                ])
                .status()
                .expect("MinGW windres");
            assert!(status.success(), "Windows resources");
            println!("cargo:rustc-link-arg-bin={bin}={}", out.join(obj).display());
        } else {
            embed_resource::compile_for(&rc, [bin], embed_resource::NONE)
                .manifest_required()
                .expect("Windows resources");
        }
    }
}
