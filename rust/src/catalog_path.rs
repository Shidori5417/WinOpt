//! Packaged catalogs take precedence. A source checkout is recognized only
//! for the standard Cargo layout. Never search the caller's working directory.
use std::path::{Path, PathBuf};

pub fn directory() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("Uygulama klasörü bulunamadı")?;
    let bundled = dir.join("catalogs");
    if bundled.try_exists().map_err(|e| e.to_string())? {
        return bundled
            .is_dir()
            .then_some(bundled)
            .ok_or_else(|| "Katalog yolu klasör değil.".into());
    }
    #[cfg(test)]
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent();
    #[cfg(not(test))]
    let root = checkout(dir);
    root.map(|p| p.join("catalogs"))
        .filter(|p| p.is_dir())
        .ok_or_else(|| format!("Katalog klasörü yok: {}", bundled.display()))
}

fn checkout(dir: &Path) -> Option<&Path> {
    if !matches!(dir.file_name()?.to_str()?, "debug" | "release") {
        return None;
    }
    let target = dir.parent()?;
    let project = target.parent()?;
    if target.file_name()? != "target"
        || project.file_name()? != "rust"
        || !project.join("Cargo.toml").is_file()
    {
        return None;
    }
    project.parent()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn development_lookup_is_limited_to_cargo_layout() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        for profile in ["debug", "release"] {
            assert_eq!(
                checkout(&project.join("target").join(profile)),
                project.parent()
            );
        }
        for path in [
            "release",
            "target",
            "other/debug",
            "target/release/WinOpt",
            "target/debug/nested",
        ] {
            assert!(checkout(&project.join(path)).is_none());
        }
    }
}
