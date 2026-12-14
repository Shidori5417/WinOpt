//! GitHub's digest is served independently of the release download. This
//! verifies integrity, not authorship. Never execute or replace an installed app.
use super::Result;
use crate::storage::{local_data, safe_dir};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Cursor, Read},
    path::PathBuf,
    process::{Command, Stdio},
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use zip::ZipArchive;
const PACKAGE: &str = "WinOpt-Rust-win-x64.zip";
const MAX: u64 = 256 * 1024 * 1024;
const API: &str = "https://api.github.com/repos/Shidori5417/WinOpt/releases/latest";
const REQUIRED: &[&str] = &[
    "winopt.exe",
    "winopt-cli.exe",
    "rust-version",
    "catalogs/ag.json",
    "catalogs/gaming.json",
    "catalogs/gizlilik.json",
    "catalogs/guc.json",
    "catalogs/kisisellestirme.json",
    "catalogs/performans.json",
    "catalogs/apps/uygulamalar.json",
];
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut value = [0; 3];
    for num in &mut value {
        let part = parts.next()?;
        *num = part.parse().ok()?;
        if part != num.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(value)
}
fn fetch(url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer holds exactly the number of UTF-16 units advertised.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("Sistem klasörü bulunamadı.".into());
    }
    let exe = PathBuf::from(String::from_utf16_lossy(&buf[..n])).join("curl.exe");
    let mut child = Command::new(exe)
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "240",
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            "WinOpt-Rust",
            "--url",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Windows curl başlatılamadı: {e}"))?;
    let mut bytes = Vec::new();
    let r = child
        .stdout
        .take()
        .ok_or("İndirme başarısız.")?
        .take(limit + 1)
        .read_to_end(&mut bytes);
    if r.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err("İndirme sınırı aşıldı veya okuma hatası.".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("GitHub indirmesi başarısız ({status})."));
    }
    Ok(bytes)
}
fn expected(asset: &Asset) -> Result<&str> {
    asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|s| {
            s.len() == 64
                && s.bytes().all(|b| b.is_ascii_hexdigit())
                && (1..=MAX).contains(&asset.size)
        })
        .ok_or("Paket boyutu veya GitHub SHA-256 özeti geçersiz.".into())
}
fn canonical(raw: &str) -> Result<String> {
    let name = raw.replace('\\', "/").to_ascii_lowercase();
    if !REQUIRED.contains(&name.as_str())
        && !matches!(
            name.as_str(),
            "winopt.ico"
                | "winopt.cmd"
                | "licenses/pawnio/copying"
                | "licenses/pawnio/intelmsr-source.zip"
                | "licenses/pawnio/intelmsr.bin"
                | "licenses/pawnio/notice.txt"
                | "catalogs/"
                | "catalogs/apps/"
                | "licenses/"
                | "licenses/pawnio/"
        )
    {
        return Err("Arşivde tanınmayan veya güvensiz yol.".into());
    }
    Ok(name)
}
fn check_zip(zip: &mut ZipArchive<Cursor<Vec<u8>>>, tag: &str) -> Result<()> {
    if zip.len() > 64 {
        return Err("Arşivde çok fazla dosya var.".into());
    }
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = canonical(f.name())?;
        total = total.saturating_add(f.size());
        if total > MAX * 4 || f.is_symlink() || f.encrypted() || !seen.insert(name.clone()) {
            return Err("Güvensiz veya tekrarlanan arşiv girdisi.".into());
        }
        if name == "rust-version" {
            let mut s = String::new();
            f.take(128)
                .read_to_string(&mut s)
                .map_err(|e| e.to_string())?;
            if s != tag {
                return Err("Rust paket sürümü doğrulanamadı.".into());
            }
        }
    }
    if REQUIRED.iter().any(|name| !seen.contains(*name)) {
        return Err("Rust paketi eksik.".into());
    }
    Ok(())
}
fn install(bytes: Vec<u8>, tag: &str) -> Result<PathBuf> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    check_zip(&mut zip, tag)?;
    let mut dir = local_data()?;
    for part in ["WinOpt-Rust", "Versions"] {
        dir.push(part);
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|e| e.to_string())?
        }
        if !safe_dir(&dir) {
            return Err("Hedef klasör güvenli değil.".into());
        }
    }
    let target = dir.join(tag);
    if target.try_exists().map_err(|e| e.to_string())? {
        return Err("Hedef sürüm zaten mevcut. Üzerine yazılmadı.".into());
    }
    let temp = dir.join(format!(
        ".{tag}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&temp).map_err(|e| e.to_string())?;
    for sub in ["catalogs", "catalogs/apps", "licenses", "licenses/PawnIO"] {
        fs::create_dir(temp.join(sub)).map_err(|e| e.to_string())?;
    }
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let path = temp.join(f.name());
        if !path.parent().is_some_and(safe_dir) {
            return Err("Güvensiz hedef.".into());
        }
        let mut out = File::create_new(path).map_err(|e| e.to_string())?;
        let len = f.size();
        let n = io::copy(&mut f.take(len + 1), &mut out).map_err(|e| e.to_string())?;
        if n != len {
            return Err("Arşiv boyutu doğrulanamadı.".into());
        }
        out.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    Ok(target.join("winopt.exe"))
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let install_now = match args {
        [cmd] if cmd == "update-check" => false,
        [cmd, flag] if cmd == "update-install" && flag == "--yes" => true,
        _ => return Err("apps update-check | apps update-install --yes".into()),
    };
    let release: Release =
        serde_json::from_slice(&fetch(API, 1024 * 1024)?).map_err(|e| e.to_string())?;
    let tag = release
        .tag_name
        .strip_prefix('v')
        .ok_or("Geçersiz sürüm etiketi.")?;
    let latest = version(tag).ok_or("Geçersiz sürüm numarası.")?;
    if release.draft || release.prerelease {
        return Err("Kararlı sürüm bulunamadı.".into());
    }
    let local = env!("CARGO_PKG_VERSION");
    println!("WinOpt Rust {local} • GitHub {tag}");
    let mut assets = release.assets.iter().filter(|a| a.name == PACKAGE);
    let Some(asset) = assets.next() else {
        let msg = "Bu sürümde Rust paketi yok. Mevcut kurulum korunuyor.";
        if install_now {
            return Err(msg.into());
        }
        println!("{msg}");
        return Ok(());
    };
    if assets.next().is_some() {
        return Err("Birden fazla Rust paketi bulundu.".into());
    }
    let installed =
        version(local.split('-').next().unwrap_or_default()).ok_or("Yerel sürüm tanınmadı.")?;
    if latest < installed || latest == installed && !local.contains('-') {
        println!("Daha yeni Rust sürümü yok.");
        return Ok(());
    }
    let hash = expected(asset)?;
    println!(
        "Rust {tag} • {} • Ayrı klasöre kurulabilir.",
        crate::storage::size(asset.size)
    );
    if install_now {
        let bytes = fetch(
            &format!("https://github.com/Shidori5417/WinOpt/releases/download/v{tag}/{PACKAGE}"),
            asset.size,
        )?;
        if bytes.len() as u64 != asset.size
            || !format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(hash)
        {
            return Err("GitHub SHA-256 veya boyut doğrulanamadı.".into());
        }
        let exe = install(bytes, tag)?;
        println!(
            "SHA-256 doğrulandı. Yeni sürümü buradan açın: {}",
            exe.display()
        );
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_tags_and_rust_paths() {
        assert_eq!(version("1.12.0"), Some([1, 12, 0]));
        for bad in [
            "01.0.0",
            "-1.2.3",
            "1.0.0/../dev",
            "1.2.3-rc",
            "+1.0.0",
            "1.2.3.4",
        ] {
            assert!(version(bad).is_none())
        }
        for bad in [
            "WinOpt.dll",
            "/winopt.exe",
            r"..\winopt.exe",
            "catalogs/../winopt.exe",
            "CON",
            "winopt.exe:stream",
            "winopt.exe.",
        ] {
            assert!(canonical(bad).is_err())
        }
        assert!(canonical(r"catalogs\apps\uygulamalar.json").is_ok());
    }
    #[test]
    fn metadata_limits() {
        let mut asset = Asset {
            name: PACKAGE.into(),
            size: 10,
            digest: Some(format!("sha256:{}", "a".repeat(64))),
        };
        assert!(expected(&asset).is_ok());
        asset.size = MAX + 1;
        assert!(expected(&asset).is_err());
        asset.size = 1;
        asset.digest = None;
        assert!(expected(&asset).is_err());
    }
    #[test]
    fn validate_before_writing() {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in REQUIRED {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(b"1.1.0").unwrap();
        }
        let mut z = ZipArchive::new(w.finish().unwrap()).unwrap();
        assert!(check_zip(&mut z, "1.1.0").is_ok());
        assert!(check_zip(&mut z, "1.2.0").is_err());
    }
}
