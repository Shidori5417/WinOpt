//! GitHub's digest is served independently of the release download. This
//! verifies integrity, not authorship. Only a separate, explicit command may launch verified files.
use super::Result;
use crate::storage::{local_data, safe_dir};
use crate::version::{Update, version};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Cursor, Read},
    path::PathBuf,
    process::{Command, Stdio},
};
use std::{
    io::Write,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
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
    if status.code() == Some(22) {
        return Err("GitHub isteği reddetti. İstek kotası dolmuş veya sürüm kaldırılmış olabilir. Daha sonra tekrar deneyin.".into());
    }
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
            if f.size() != tag.len() as u64 {
                return Err("Sürüm dosyasının uzunluğu geçersiz.".into());
            }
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

fn versions_dir() -> Result<PathBuf> {
    let mut dir = local_data()?;
    for part in ["WinOpt-Rust", "Versions"] {
        dir.push(part);
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|e| e.to_string())?;
        }
        if !safe_dir(&dir) {
            return Err("Hedef klasör güvenli değil.".into());
        }
    }
    Ok(dir)
}
fn verify_bytes(bytes: &[u8], info: &Update) -> Result<()> {
    if bytes.len() as u64 != info.size
        || !format!("{:x}", Sha256::digest(bytes)).eq_ignore_ascii_case(&info.digest)
    {
        return Err("GitHub SHA-256 veya boyut doğrulanamadı.".into());
    }
    Ok(())
}

fn archive(dir: &Path, info: &Update) -> Result<Vec<u8>> {
    let cache = dir.join(format!("{}.zip", info.digest));
    if fs::symlink_metadata(&cache)
        .is_ok_and(|m| m.is_file() && m.len() == info.size && m.file_attributes() & 0x400 == 0)
    {
        let mut bytes = Vec::new();
        if File::open(&cache)
            .and_then(|f| f.take(info.size + 1).read_to_end(&mut bytes))
            .is_ok()
            && verify_bytes(&bytes, info).is_ok()
        {
            return Ok(bytes);
        }
    }
    let bytes = fetch(
        &format!(
            "https://github.com/Shidori5417/WinOpt/releases/download/v{}/{PACKAGE}",
            info.tag
        ),
        info.size,
    )?;
    verify_bytes(&bytes, info)?;
    // Cache only verified archives. A concurrent downloader may already own this path.
    if let Ok(mut f) = File::create_new(&cache)
        && f.write_all(&bytes).and_then(|_| f.sync_all()).is_err()
    {
        drop(f);
        let _ = fs::remove_file(&cache);
    }

    Ok(bytes)
}
const DIRS: [&str; 4] = ["catalogs", "catalogs/apps", "licenses", "licenses/PawnIO"];
struct Stage(PathBuf, bool);
impl Drop for Stage {
    fn drop(&mut self) {
        // Remove only the private, still-unpublished extraction directory.
        if self.1 && safe_dir(&self.0) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
type Archive = ZipArchive<Cursor<Vec<u8>>>;
fn install(dir: &Path, zip: &mut Archive, tag: &str, local: &str) -> Result<PathBuf> {
    if version(tag).is_none() || !safe_dir(dir) {
        return Err("Geçersiz sürüm veya klasör.".into());
    }
    check_zip(zip, tag)?;
    let target = dir.join(tag);
    if target.try_exists().map_err(|e| e.to_string())? {
        return Ok(target);
    }
    let temp = dir.join(format!(
        ".{tag}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&temp).map_err(|e| e.to_string())?;
    let mut stage = Stage(temp, true);
    for sub in DIRS {
        fs::create_dir(stage.0.join(sub)).map_err(|e| e.to_string())?;
    }
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let path = stage.0.join(f.name());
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
    if let (Some(source), Some(dest)) = (version(local), version(tag))
        && source < dest
    {
        let mut f =
            File::create_new(stage.0.join("previous-version")).map_err(|e| e.to_string())?;
        f.write_all(local.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
    }
    fs::rename(&stage.0, &target).map_err(|e| e.to_string())?;
    stage.1 = false;
    Ok(target)
}

// Check the entire folder, including unexpected DLLs. Keep the verified files
// open without write or delete sharing until the new process has started.
fn verify_tree(dir: &Path, zip: &mut Archive) -> Result<Vec<File>> {
    let mut expected = BTreeSet::new();
    let mut locked = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = canonical(entry.name())?;
        let path = dir.join(&name);
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !path.parent().is_some_and(safe_dir)
            || !meta.is_file()
            || meta.file_attributes() & 0x400 != 0
            || meta.len() != entry.size()
        {
            return Err(format!("Dosya doğrulanamadı • {name}"));
        }
        let mut file = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .map_err(|e| e.to_string())?;
        let mut actual = Sha256::new();
        let mut wanted = Sha256::new();
        let len = entry.size();
        let count = io::copy(&mut entry.take(len + 1), &mut wanted).map_err(|e| e.to_string())?;
        io::copy(&mut file, &mut actual).map_err(|e| e.to_string())?;
        if count != len || actual.finalize() != wanted.finalize() {
            return Err(format!("Dosya değişmiş • {name}"));
        }
        expected.insert(name);
        locked.push(file);
    }
    for sub in std::iter::once("").chain(DIRS) {
        let parent = if sub.is_empty() {
            dir.to_owned()
        } else {
            dir.join(sub)
        };
        if !safe_dir(&parent) {
            return Err("Sürüm klasörü doğrulanamadı.".into());
        }
        for e in fs::read_dir(parent).map_err(|e| e.to_string())? {
            let e = e.map_err(|e| e.to_string())?;
            let kind = e.file_type().map_err(|e| e.to_string())?;
            let raw = e
                .file_name()
                .into_string()
                .map_err(|_| "Geçersiz dosya adı.")?;
            let name = if sub.is_empty() {
                raw
            } else {
                format!("{sub}/{raw}")
            }
            .to_ascii_lowercase();
            if kind.is_dir() && DIRS.iter().any(|v| v.eq_ignore_ascii_case(&name)) {
                continue;
            }
            if kind.is_file() && (name == "previous-version" || expected.remove(&name)) {
                continue;
            }
            return Err(format!("Sürüm klasöründe beklenmeyen öğe • {name}"));
        }
    }
    if !expected.is_empty() {
        return Err("Sürüm dosyaları eksik.".into());
    }
    Ok(locked)
}

fn inspect(release: Release, local: &str, previous: Option<&str>) -> Result<Update> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .ok_or("Geçersiz sürüm etiketi.")?;
    let latest = version(tag).ok_or("Geçersiz sürüm numarası.")?;
    if release.draft || release.prerelease {
        return Err("Kararlı sürüm bulunamadı.".into());
    }
    let installed =
        version(local.split('-').next().unwrap_or_default()).ok_or("Yerel sürüm tanınmadı.")?;
    if let Some(older) = previous
        && (older != tag || latest >= installed)
    {
        return Err("Önceki sürüm etiketi doğrulanamadı.".into());
    }
    let mut info = Update {
        available: false,
        tag: tag.into(),
        size: 0,
        digest: String::new(),
        rollback: previous.is_some(),
        prepared: false,
        message: String::new(),
    };
    let mut assets = release.assets.iter().filter(|a| a.name == PACKAGE);
    if let Some(asset) = assets.next() {
        info.available = true;
        if assets.next().is_some() {
            return Err("Birden fazla Rust paketi bulundu.".into());
        }
        if previous.is_none() && (latest < installed || latest == installed && !local.contains('-'))
        {
            info.message = "Daha yeni Rust sürümü yok.".into();
        } else {
            info.digest = expected(asset)?.to_ascii_lowercase();
            info.size = asset.size;
            info.message = if info.rollback {
                "Önceki Rust sürümü ayrı klasörde hazırlanabilir."
            } else {
                "Yeni Rust sürümü ayrı klasörde hazırlanabilir."
            }
            .into();
        }
    } else {
        info.message = "Bu sürümde Rust paketi yok. Mevcut kurulum korunuyor.".into();
    }
    Ok(info)
}
#[derive(Debug, PartialEq)]
enum Mode {
    Check,
    Install,
    Open,
}
struct Request<'a> {
    mode: Mode,
    rollback: bool,
    json: bool,
    pin: Option<(&'a str, &'a str)>,
}
impl<'a> Request<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let Some((cmd, options)) = args.split_first() else {
            return Err("Güncelleme komutu eksik.".into());
        };
        let mode = match cmd.as_str() {
            "update-check" => Mode::Check,
            "update-install" => Mode::Install,
            "update-open" => Mode::Open,
            _ => return Err("Geçersiz güncelleme komutu.".into()),
        };
        let mut json = false;
        let mut yes = false;
        let mut rollback = false;
        let mut pin = None;
        let mut it = options.iter().map(String::as_str);
        while let Some(arg) = it.next() {
            match arg {
                "--json" if !json => json = true,
                "--yes" if !yes => yes = true,
                "--previous" if !rollback => rollback = true,
                "--expected" if pin.is_none() => {
                    let tag = it
                        .next()
                        .filter(|v| version(v).is_some())
                        .ok_or("Beklenen sürüm geçersiz.")?;
                    let digest = it
                        .next()
                        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or("Beklenen SHA-256 geçersiz.")?;
                    pin = Some((tag, digest));
                }
                _ => return Err("Geçersiz güncelleme seçeneği.".into()),
            }
        }
        if (mode == Mode::Check && (yes || pin.is_some()))
            || (mode != Mode::Check && !yes)
            || (mode == Mode::Open && pin.is_none())
        {
            return Err(
                "Açmak için --expected SÜRÜM SHA256 ve --yes, indirmek için --yes gerekli.".into(),
            );
        }
        Ok(Self {
            mode,
            rollback,
            json,
            pin,
        })
    }
    fn matches(&self, info: &Update) -> bool {
        self.pin.is_none_or(|(tag, digest)| {
            tag == info.tag && digest.eq_ignore_ascii_case(&info.digest)
        })
    }
}
#[cfg(feature = "installer")]
#[allow(dead_code)]
pub(crate) fn setup(bytes: &[u8], verify: bool) -> Result<PathBuf> {
    let tag = env!("CARGO_PKG_VERSION");
    let mut zip = ZipArchive::new(Cursor::new(bytes.to_vec())).map_err(|e| e.to_string())?;
    let temp;
    let dir = if verify {
        let stage = std::env::temp_dir().join(format!(
            "WinOpt-verify-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&stage).map_err(|e| e.to_string())?;
        temp = Stage(stage, true);
        temp.0.clone()
    } else {
        versions_dir()?
    };
    let target = install(&dir, &mut zip, tag, tag)?;
    let _locks = verify_tree(&target, &mut zip)?;
    if !verify {
        crate::path::activate(&target, None)?;
    }
    Ok(target)
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let req = Request::parse(args)?;
    if req.mode != Mode::Check
        && (!cfg!(target_arch = "x86_64")
            || unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 })
    {
        return Err(
            "Paket hazırlamak ve açmak için WinOpt x64'ü normal kullanıcı olarak çalıştırın."
                .into(),
        );
    }
    let previous = if req.rollback {
        Some(crate::version::previous().ok_or("Önceki kararlı Rust sürümü kayıtlı değil.")?)
    } else {
        None
    };
    let url = previous.as_ref().map_or_else(
        || API.to_string(),
        |tag| format!("https://api.github.com/repos/Shidori5417/WinOpt/releases/tags/v{tag}"),
    );
    let release = serde_json::from_slice(&fetch(&url, 1024 * 1024)?).map_err(|e| e.to_string())?;
    let local = env!("CARGO_PKG_VERSION");
    let mut info = inspect(release, local, previous.as_deref())?;
    if !req.matches(&info) {
        return Err("Sürüm veya paket özeti değişti. Tekrar denetleyin.".into());
    }
    if req.mode != Mode::Check && info.size > 0 {
        let dir = versions_dir()?;
        let bytes = archive(&dir, &info)?;
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let target = if req.mode == Mode::Open {
            check_zip(&mut zip, &info.tag)?;
            dir.join(&info.tag)
        } else {
            install(&dir, &mut zip, &info.tag, local)?
        };
        let _locks = verify_tree(&target, &mut zip)?;
        let exe = target.join("winopt.exe");
        info.prepared = true;
        if req.mode == Mode::Open {
            Command::new(&exe)
                .current_dir(&target)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Sürüm açılamadı • {e}"))?;
            info.message = format!("Rust {} açıldı. Bu pencere açık kalacak.", info.tag);
        } else {
            info.message = format!("SHA-256 ve dosyalar doğrulandı. Hazır • {}", exe.display());
        }
        if ((req.mode == Mode::Install && !req.rollback)
            || (req.mode == Mode::Open && req.rollback))
            && std::env::current_exe().map_err(|e| e.to_string())?.parent()
                == Some(dir.join(local).as_path())
            && crate::path::activate(&target, Some(&dir.join(local)))?
        {
            info.message.push_str(" Başlat kısayolu güncellendi.");
        }
    } else if req.mode != Mode::Check && !info.available {
        return Err(info.message);
    }
    if req.json {
        serde_json::to_writer(std::io::stdout().lock(), &info).map_err(|e| e.to_string())?;
    } else {
        println!(
            "WinOpt Rust {local} • GitHub {}\n{}",
            info.tag, info.message
        );
        if info.size > 0 {
            println!(
                "{} • SHA-256 {}",
                crate::storage::size(info.size),
                info.digest
            );
        }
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
        let root = std::env::temp_dir().join(format!(
            "winopt-fixture-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root).unwrap();
        let root = Stage(root, true);
        let target = install(&root.0, &mut z, "1.1.0", "1.0.9").unwrap();
        assert_eq!(
            crate::version::previous_at(&target, "1.1.0").as_deref(),
            Some("1.0.9")
        );
        assert!(crate::version::previous_at(&target, "1.0.9").is_none());
        let locks = verify_tree(&target, &mut z).unwrap();
        let exe = target.join("winopt.exe");
        assert!(fs::write(&exe, b"other").is_err());
        drop(locks);
        let extra = target.join("extra.dll");
        fs::write(&extra, b"").unwrap();
        assert!(verify_tree(&target, &mut z).is_err());
        fs::remove_file(extra).unwrap();
        fs::write(&exe, b"other").unwrap();
        install(&root.0, &mut z, "1.1.0", "1.0.8").unwrap();
        assert!(verify_tree(&target, &mut z).is_err());
        assert_eq!(fs::read(exe).unwrap(), b"other");
    }
    #[test]
    fn rollback_is_bound_to_verified_release() {
        let release = || Release {
            tag_name: "v1.1.0".into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: PACKAGE.into(),
                size: 4,
                digest: Some(format!("sha256:{}", "b".repeat(64))),
            }],
        };
        assert!(inspect(release(), "1.2.0", Some("1.0.0")).is_err());
        assert!(inspect(release(), "1.1.0", Some("1.1.0")).is_err());
        assert_eq!(inspect(release(), "1.2.0", None).unwrap().size, 0);
        let mut info = inspect(release(), "1.2.0", Some("1.1.0")).unwrap();
        assert!(info.rollback);
        let args = [
            "update-open",
            "--yes",
            "--previous",
            "--expected",
            "1.1.0",
            &info.digest,
        ]
        .map(String::from);
        assert!(Request::parse(&args[..3]).is_err());
        assert!(Request::parse(&args[..1]).is_err());
        let request = Request::parse(&args).unwrap();
        assert!(request.matches(&info));
        info.digest = "c".repeat(64);
        assert!(!request.matches(&info));
        let mut old = release();
        old.assets.clear();
        assert!(!inspect(old, "1.0.9", None).unwrap().available);
    }
    #[test]
    fn verify_local_build_if_supplied() {
        let Some(path) = std::env::var_os("WINOPT_VERIFY_PACKAGE") else {
            return;
        };
        let path = PathBuf::from(path);
        let mut zip = ZipArchive::new(Cursor::new(fs::read(&path).unwrap())).unwrap();
        check_zip(&mut zip, env!("CARGO_PKG_VERSION")).unwrap();
        verify_tree(&path.parent().unwrap().join("WinOpt"), &mut zip).unwrap();
    }
}
