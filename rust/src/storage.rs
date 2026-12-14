//! Storage inspection. Only an explicitly confirmed cleanup may request DELETE access.
use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::BTreeMap,
    fs::{self, File, Metadata, OpenOptions},
    io::{Read, Seek},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use windows_sys::Win32::Storage::FileSystem::*;

const EXCLUDED: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_SYSTEM
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_ENCRYPTED;

fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        n /= 1024.;
        if n < 1024. {
            return format!("{n:.1} {unit}").replace('.', ",");
        }
    }
    unreachable!()
}

fn fixed(root: &Path) -> bool {
    let drive: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: drive is NUL-terminated and remains live throughout the call.
    unsafe { GetDriveTypeW(drive.as_ptr()) == 3 } // DRIVE_FIXED
}

fn volumes() {
    // SAFETY: GetLogicalDrives takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    for n in 0..26 {
        if mask & (1 << n) == 0 {
            continue;
        }
        let root = format!("{}:\\", char::from(b'A' + n));
        if !fixed(Path::new(&root)) {
            continue;
        }
        let mut total = 0;
        let mut free = 0;
        let wide: Vec<_> = root.encode_utf16().chain([0]).collect();
        // SAFETY: path is terminated, both output pointers point at distinct u64s.
        if unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
        } != 0
            && total != 0
        {
            let pct = total.saturating_sub(free) as f64 * 100. / total as f64;
            println!(
                "{root}   %{pct:.0} dolu   •   {} boş / {}",
                size(free),
                size(total)
            );
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct History {
    time: String,
    days: i32,
    groups: Vec<String>,
    deleted: u64,
    bytes: u64,
    skipped: u64,
}

fn record(json: &str) -> Option<(DateTime<FixedOffset>, History)> {
    let h: History = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let time = DateTime::parse_from_rfc3339(&h.time).ok()?;
    if h.groups.is_empty() || time.timestamp() <= -62135596800 {
        return None;
    }
    Some((time, h))
}

fn history(root: &Path) -> Result<(), String> {
    let dir = root.join(r"WinOpt\CleanupHistory");
    let mut rows = Vec::new();
    if dir.exists() && safe_dir(&dir) {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            let Some(meta) = entry
                .metadata()
                .ok()
                .filter(|m| m.is_file() && m.len() < 1024 * 1024)
            else {
                continue;
            };
            if let Some((mut file, _)) = checked_open(&path, &meta, Access::Read) {
                let mut json = String::new();
                if file.read_to_string(&mut json).is_ok()
                    && let Some(row) = record(&json)
                {
                    rows.push(row);
                }
            }
        }
    }
    if rows.is_empty() {
        println!("Henüz temizlik kaydı yok.");
    }
    rows.sort_by_key(|r| Reverse(r.0));
    for (time, h) in rows {
        println!(
            "{} • {} gün • {}\n{} silindi • {} • {} atlandı",
            time.with_timezone(&Local).format("%d.%m.%Y %H:%M"),
            h.days,
            h.groups.join(", "),
            h.deleted,
            size(h.bytes),
            h.skipped
        );
    }
    Ok(())
}

fn safe_dir(path: &Path) -> bool {
    path.ancestors().all(|p| {
        fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_dir()
                && m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE)
                    == 0
        })
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity(u32, u32, u32);

// Check the final destination and single link count through the handle we use.
fn identity(file: &File, path: &Path) -> Option<Identity> {
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let full: Vec<_> = r"\\?\"
        .encode_utf16()
        .chain(path.as_os_str().encode_wide())
        .collect();
    let mut actual = vec![0u16; full.len() + 1];
    // SAFETY: the handle is borrowed from file and the buffer length is in wide characters.
    let len = unsafe {
        if GetFileInformationByHandle(handle, &mut info) == 0 || info.nNumberOfLinks != 1 {
            return None;
        }
        GetFinalPathNameByHandleW(handle, actual.as_mut_ptr(), actual.len() as u32, 0)
    } as usize;
    if len != full.len()
        || (actual[..len] != full
            && String::from_utf16(&actual[..len]).ok()?.to_lowercase()
                != String::from_utf16(&full).ok()?.to_lowercase())
    {
        return None;
    }
    Some(Identity(
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

enum Access {
    Read,
    Inspect,
    Delete(Identity),
}
fn checked_open(path: &Path, expected: &Metadata, access: Access) -> Option<(File, Identity)> {
    let mut opt = OpenOptions::new();
    match access {
        Access::Read => opt.read(true).share_mode(FILE_SHARE_READ),
        Access::Inspect => opt.access_mode(FILE_READ_ATTRIBUTES),
        Access::Delete(_) => opt.access_mode(FILE_READ_ATTRIBUTES | DELETE).share_mode(0),
    };
    let file = opt
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let id = identity(&file, path)?;
    if let Access::Delete(previous) = access
        && id != previous
    {
        return None;
    }
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & EXCLUDED != 0
        || (!matches!(access, Access::Read) && meta.permissions().readonly())
        || meta.len() != expected.len()
        || meta.last_write_time() != expected.last_write_time()
        || meta.creation_time() != expected.creation_time()
    {
        return None;
    }
    Some((file, id))
}

fn chromium_profile(name: &str) -> bool {
    name == "Default"
        || name
            .strip_prefix("Profile ")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
}

fn cache_file(name: &str, chromium: bool) -> bool {
    if chromium {
        name.split_once('_').is_some_and(|(hex, suffix)| {
            hex.len() == 16
                && hex.bytes().all(|c| c.is_ascii_hexdigit())
                && matches!(suffix, "0" | "1" | "s")
        })
    } else {
        name.len() == 40 && name.bytes().all(|c| c.is_ascii_hexdigit())
    }
}

enum Mode {
    Analysis,
    Temp,
    Dump,
    Browser(bool),
}

struct Item {
    path: PathBuf,
    meta: Metadata,
    identity: Option<Identity>,
}

#[derive(Default)]
struct Scan {
    files: Vec<Item>,
    skipped: usize,
}

impl Scan {
    fn walk(&mut self, root: PathBuf, mode: Mode, cutoff: SystemTime) {
        if !root.exists() {
            return;
        }
        if !safe_dir(&root) {
            self.skipped += 1;
            return;
        }
        let mut dirs = vec![root];
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = fs::read_dir(dir) else {
                self.skipped += 1;
                continue;
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    self.skipped += 1;
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    self.skipped += 1;
                    continue;
                };
                if meta.file_attributes() & EXCLUDED != 0 {
                    self.skipped += 1;
                    continue;
                }
                let path = entry.path();
                if meta.is_dir() {
                    if matches!(mode, Mode::Temp | Mode::Analysis) {
                        dirs.push(path);
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                let mut identity = None;
                if !matches!(mode, Mode::Analysis) {
                    if !meta.created().is_ok_and(|t| t < cutoff)
                        || !meta.modified().is_ok_and(|t| t < cutoff)
                    {
                        continue;
                    }
                    match mode {
                        Mode::Dump
                            if !path
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("dmp")) =>
                        {
                            continue;
                        }
                        Mode::Browser(chromium)
                            if !cache_file(&entry.file_name().to_string_lossy(), chromium) =>
                        {
                            continue;
                        }
                        _ => (),
                    }
                    let Some((_, id)) = checked_open(&path, &meta, Access::Inspect) else {
                        self.skipped += 1;
                        continue;
                    };
                    identity = Some(id);
                }
                self.files.push(Item {
                    path,
                    meta,
                    identity,
                });
            }
        }
        self.files.sort_by_key(|f| Reverse(f.meta.len()));
    }
}

fn cleanup(local: &Path, browsers: bool, details: bool, apply: bool) -> Result<(), String> {
    let cutoff = SystemTime::now() - Duration::from_secs(14 * 86400);
    let mut groups = Vec::new();
    for (dir, name, mode) in [
        ("Temp", "Geçici dosyalar", Mode::Temp),
        ("CrashDumps", "Çökme dökümleri", Mode::Dump),
        ("D3DSCache", "DirectX önbelleği", Mode::Temp),
    ] {
        let mut scan = Scan::default();
        scan.walk(local.join(dir), mode, cutoff);
        groups.push((name.to_owned(), scan));
    }
    if browsers {
        for (name, dir, chromium) in [
            ("Chrome", r"Google\Chrome\User Data", true),
            ("Edge", r"Microsoft\Edge\User Data", true),
            ("Brave", r"BraveSoftware\Brave-Browser\User Data", true),
            ("Firefox", r"Mozilla\Firefox\Profiles", false),
            ("Zen", r"zen\Profiles", false),
        ] {
            let root = local.join(dir);
            if !safe_dir(&root) {
                continue;
            }
            let mut scan = Scan::default();
            if let Ok(profiles) = fs::read_dir(root) {
                for profile in profiles.flatten() {
                    if chromium && !chromium_profile(&profile.file_name().to_string_lossy()) {
                        continue;
                    }
                    let cache = profile.path().join(if chromium {
                        r"Cache\Cache_Data"
                    } else {
                        r"cache2\entries"
                    });
                    scan.walk(cache, Mode::Browser(chromium), cutoff);
                }
            } else {
                scan.skipped += 1;
            }
            groups.push((format!("{name} önbelleği"), scan));
        }
    }
    let (mut count, mut total, mut skipped) = (0, 0u64, 0);
    for (name, scan) in &groups {
        skipped += scan.skipped;
        if scan.files.is_empty() {
            continue;
        }
        let bytes: u64 = scan.files.iter().map(|f| f.meta.len()).sum();
        total += bytes;
        count += scan.files.len();
        println!("{name} • {} dosya • {}", scan.files.len(), size(bytes));
        if details {
            for f in &scan.files {
                println!("  {} • {}", f.path.display(), size(f.meta.len()));
            }
        }
    }
    println!(
        "14 günden eski {count} dosya • {} • {skipped} öğe atlandı",
        size(total)
    );
    if !apply {
        println!("Salt okunur tarama");
        return Ok(());
    }
    if count == 0 {
        return Ok(());
    }
    let (mut log, _) = new_log("CleanupHistory")?;
    let mut result = History {
        time: Local::now().to_rfc3339(),
        days: 14,
        groups: Vec::new(),
        deleted: 0,
        bytes: 0,
        skipped: 0,
    };
    for (group, scan) in groups {
        if !scan.files.is_empty() {
            result.groups.push(group);
        }
        for item in scan.files {
            if delete_candidate(local, &item, cutoff).is_some() {
                result.deleted += 1;
                result.bytes += item.meta.len();
            } else {
                result.skipped += 1;
            }
        }
    }
    println!(
        "{} silindi • {} • {} atlandı",
        result.deleted,
        size(result.bytes),
        result.skipped
    );
    save_log(&mut log, &result)?;
    if result.skipped != 0 {
        return Err(
            "Bazı dosyalar değişti veya kullanımda. Ayrıntılar için geçmişi inceleyin.".into(),
        );
    }
    Ok(())
}

fn hash(item: &Item, buf: &mut [u8]) -> Option<[u8; 32]> {
    let (mut file, _) = checked_open(&item.path, &item.meta, Access::Read)?;
    let mut digest = Sha256::new();
    loop {
        let n = file.read(buf).ok()?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Some(digest.finalize().into())
}

fn duplicate_groups(files: &[Item]) -> (Vec<Vec<&Item>>, usize) {
    let mut groups = Vec::new();
    let mut skipped = 0;
    let mut buf = vec![0; 128 * 1024];
    for chunk in files.chunk_by(|a, b| a.meta.len() == b.meta.len()) {
        if chunk.len() < 2 || chunk[0].meta.len() == 0 {
            continue;
        }
        let mut by_hash = BTreeMap::new();
        for f in chunk {
            if let Some(key) = hash(f, &mut buf) {
                by_hash.entry(key).or_insert_with(Vec::new).push(f);
            } else {
                skipped += 1;
            }
        }
        groups.extend(by_hash.into_values().filter(|g| g.len() > 1));
    }
    groups.sort_by_key(|g| Reverse(extra(g)));
    (groups, skipped)
}

fn extra(group: &[&Item]) -> u64 {
    group[0].meta.len().saturating_mul((group.len() - 1) as u64)
}

fn local_path(path: &Path) -> Result<PathBuf, String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || !fixed(path.ancestors().last().unwrap())
        || !safe_dir(&path)
    {
        return Err(
            "Yerel bir sabit sürücüden erişilebilir, bağlantı olmayan bir klasör seçin.".into(),
        );
    }
    Ok(path)
}

// Get LocalAppData from the current user's known folders. A caller may supply
// arbitrary environment variables and must not be able to redirect deletion.
pub(crate) fn local_data() -> Result<PathBuf, String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetFolderPathW(
            hwnd: *mut std::ffi::c_void,
            csidl: i32,
            token: *mut std::ffi::c_void,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    let mut path = [0u16; 260];
    // SAFETY: SHGetFolderPathW requires a MAX_PATH buffer. CSIDL_LOCAL_APPDATA
    // selects this account and neither creates folders nor changes settings.
    let hr = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            0x1c,
            std::ptr::null_mut(),
            0,
            path.as_mut_ptr(),
        )
    };
    let n = path.iter().position(|&c| c == 0).unwrap_or(0);
    if hr != 0 || n == 0 {
        return Err("Yerel kullanıcı klasörü bulunamadı.".into());
    }
    let p = PathBuf::from(std::ffi::OsString::from_wide(&path[..n]));
    if !p.is_absolute() {
        return Err("Yerel kullanıcı klasörü geçersiz.".into());
    }
    local_path(&p)
}

pub(crate) fn new_log(folder: &str) -> Result<(File, String), String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    if !matches!(folder, "DebloatHistory" | "CleanupHistory") {
        return Err("Geçersiz günlük klasörü.".into());
    }
    let mut dir = local_data()?;
    for segment in ["WinOpt", folder] {
        dir.push(segment);
        if !dir.exists() {
            fs::create_dir(&dir).map_err(|e| e.to_string())?;
        }
        if !safe_dir(&dir) {
            return Err("Günlük klasörü güvenli değil.".into());
        }
    }
    let mut random = [0u8; 16];
    // SAFETY: the system RNG writes precisely the indicated number of bytes.
    if unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            random.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err("Günlük kimliği oluşturulamadı.".into());
    }
    let hex = format!("{:032x}", u128::from_be_bytes(random));
    let id = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let path = dir.join(format!("{hex}.json"));
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
        .map_err(|e| e.to_string())?;
    identity(&file, &path).ok_or("Günlük dosyası doğrulanamadı.")?;
    Ok((file, id))
}

pub(crate) fn save_log(file: &mut File, value: &impl Serialize) -> Result<(), String> {
    let b = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    file.rewind()
        .and_then(|_| std::io::Write::write_all(file, &b))
        .and_then(|_| file.set_len(b.len() as u64))
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("Geçmiş yazılamadı. {e}"))
}

fn allowed_target(local: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(local) else {
        return false;
    };
    if relative
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return false;
    }
    let mut parts = relative.iter();
    let folder = parts.next().and_then(|p| p.to_str());
    let Some(file) = parts.next() else {
        return false;
    };
    match folder {
        Some("Temp" | "D3DSCache") => true,
        Some("CrashDumps") => {
            parts.next().is_none()
                && Path::new(file)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dmp"))
        }
        _ => false,
    }
}

fn delete_candidate(local: &Path, item: &Item, cutoff: SystemTime) -> Option<()> {
    if !allowed_target(local, &item.path)
        || !safe_dir(item.path.parent()?)
        || item.meta.created().ok()? >= cutoff
        || item.meta.modified().ok()? >= cutoff
    {
        return None;
    }
    let (file, _) = checked_open(&item.path, &item.meta, Access::Delete(item.identity?))?;
    // SAFETY: FileDispositionInfo consumes one BOOLEAN. No second path lookup
    // after verifying the identity, attributes, timestamps and number of links.
    let delete = 1u8;
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&delete as *const u8).cast(),
            1,
        )
    };
    (ok != 0).then_some(())
}

fn analyze(dir: &str, duplicates: bool) -> Result<(), String> {
    if dir.is_empty() {
        return Err("Klasör yolu gerekli.".into());
    }
    let mut scan = Scan::default();
    scan.walk(
        local_path(Path::new(dir))?,
        Mode::Analysis,
        SystemTime::now(),
    );
    if duplicates {
        let (groups, skipped) = duplicate_groups(&scan.files);
        for g in &groups {
            println!(
                "{} kopya • Her biri {} • Fazladan {}",
                g.len(),
                size(g[0].meta.len()),
                size(extra(g))
            );
            for f in g {
                println!("  {}", f.path.display());
            }
        }
        println!(
            "{} grup • {skipped} dosya karşılaştırılamadı.",
            groups.len()
        );
    } else {
        for f in &scan.files {
            println!("{} • {}", size(f.meta.len()), f.path.display());
        }
    }
    println!(
        "{} dosya • {} öğe atlandı • Salt okunur tarama",
        scan.files.len(),
        scan.skipped
    );
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    if let [cmd, dir] = args
        && matches!(cmd.as_str(), "--large" | "--duplicates")
    {
        return analyze(dir, cmd == "--duplicates");
    }
    let show_history = matches!(args,[arg] if arg=="--history");
    let clean =
        matches!(args,[cmd,mode] if cmd=="--clean" && matches!(mode.as_str(),"--yes"|"--dry-run"));
    if !show_history
        && !clean
        && args
            .iter()
            .any(|s| !matches!(s.as_str(), "--browsers" | "--details"))
    {
        return Err("storage [--details] [--browsers] | --history | --large KLASÖR | --duplicates KLASÖR | --clean (--dry-run | --yes)".into());
    }
    let local = local_data()?;
    if show_history {
        return history(&local);
    }
    volumes();
    cleanup(
        &local,
        args.iter().any(|s| s == "--browsers"),
        args.iter().any(|s| s == "--details"),
        clean && args[1] == "--yes",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_targets_and_confirmation_are_restricted() {
        let local = Path::new(r"C:\Local");
        for path in [r"Temp\a\old.tmp", r"CrashDumps\demo.DMP", r"D3DSCache\test"] {
            assert!(allowed_target(local, &local.join(path)));
        }
        for path in [
            r"Temp\..\secret",
            r"TempX\file",
            r"CrashDumps\sub\file.dmp",
            r"CrashDumps\doc.txt",
            r"Zen\Profiles\cache2\file",
            r"C:\other\Temp\file",
        ] {
            assert!(!allowed_target(local, &local.join(path)));
        }
        for args in [
            vec!["--clean"],
            vec!["--yes"],
            vec!["--clean", "--yes", "--dry-run"],
            vec!["--browsers", "--clean", "--yes"],
        ] {
            assert!(run(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1536), "1,5 KiB");
        assert_eq!(size(1 << 30), "1,0 GiB");
    }

    #[test]
    fn cache_names_are_strict() {
        assert!(chromium_profile("Default") && chromium_profile("Profile 10"));
        assert!(!chromium_profile("Profile ") && !chromium_profile("Guest Profile"));
        assert!(cache_file("0123456789abcdef_s", true));
        assert!(!cache_file("0123456789abcdef_2", true));
        assert!(cache_file(&"a".repeat(40), false));
        assert!(!cache_file("cookies.sqlite", false));
    }

    #[test]
    fn history_accepts_csharp_records_only_when_valid() {
        let row = r#"{"Time":"2026-12-12T20:12:10.4445556+00:00","Days":14,"Groups":["Önbellek"],"Deleted":1,"Bytes":13,"Skipped":0}"#;
        assert_eq!(record(row).unwrap().1.bytes, 13);
        assert!(record(&row.replace(":13", ":-1")).is_none());
        assert!(record(&row.replace("[\"Önbellek\"]", "[]")).is_none());
    }

    #[test]
    fn identical_content_only_and_no_hardlinks() {
        let path = std::env::temp_dir().join(format!(
            "winopt-storage-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        for (name, data) in [
            ("a", "123"),
            ("b", "123"),
            ("c", "321"),
            ("d", "123"),
            ("zero", ""),
            ("empty", ""),
        ] {
            fs::write(path.join(name), data).unwrap();
        }
        fs::hard_link(path.join("d"), path.join("link")).unwrap();
        let mut scan = Scan::default();
        scan.walk(path.clone(), Mode::Analysis, SystemTime::now());
        let (groups, skipped) = duplicate_groups(&scan.files);
        assert_eq!(skipped, 2);
        assert_eq!(groups.len(), 1);
        assert_eq!(extra(&groups[0]), 3);
        let mut recent = Scan::default();
        recent.walk(
            path.clone(),
            Mode::Temp,
            SystemTime::now() - Duration::from_secs(86400),
        );
        assert!(recent.files.is_empty());
        for name in ["a", "b", "c", "d", "zero", "empty", "link"] {
            fs::remove_file(path.join(name)).unwrap();
        }
        fs::remove_dir(path).unwrap();
    }
}
