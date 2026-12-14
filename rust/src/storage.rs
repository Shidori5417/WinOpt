//! Storage inspection. Only an explicitly confirmed cleanup may request DELETE access.
use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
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

pub(crate) use crate::cleanup_report::size;
use crate::cleanup_report::{Candidate, Report, Volume};
fn fixed(root: &Path) -> bool {
    let drive: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: drive is NUL-terminated and remains live throughout the call.
    unsafe { GetDriveTypeW(drive.as_ptr()) == 3 } // DRIVE_FIXED
}

fn volumes() -> Vec<Volume> {
    let mut drives = Vec::new();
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
            drives.push(Volume { root, total, free });
        }
    }
    drives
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

pub(crate) fn safe_dir(path: &Path) -> bool {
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

// Windows may supply TEMP using DOS 8.3 aliases. Expand names only, never
// resolve a junction or symlink into the expected destination.
fn expected_name(path: &Path) -> Option<Vec<u16>> {
    let mut full: Vec<u16> = r"\\?\"
        .encode_utf16()
        .chain(path.as_os_str().encode_wide())
        .collect();
    if !full.contains(&u16::from(b'~')) {
        return Some(full);
    }
    full.push(0);
    // SAFETY: full is NUL-terminated. The sizing call includes the terminator.
    let needed = unsafe { GetLongPathNameW(full.as_ptr(), std::ptr::null_mut(), 0) };
    if !(1..=32768).contains(&needed) {
        return None;
    }
    let mut expanded = vec![0u16; needed as usize];
    // SAFETY: expanded contains needed writable UTF-16 code units.
    let len = unsafe { GetLongPathNameW(full.as_ptr(), expanded.as_mut_ptr(), needed) };
    if len == 0 || len >= needed {
        return None;
    }
    expanded.truncate(len as usize);
    Some(expanded)
}

// Check the final destination and single link count through the handle we use.
fn identity(file: &File, path: &Path) -> Option<Identity> {
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let full = expected_name(path)?;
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

const BROWSERS: &[(&str, &str, bool, &str)] = &[
    ("Chrome", r"Google\Chrome\User Data", true, "chrome.exe"),
    ("Edge", r"Microsoft\Edge\User Data", true, "msedge.exe"),
    (
        "Brave",
        r"BraveSoftware\Brave-Browser\User Data",
        true,
        "brave.exe",
    ),
    ("Firefox", r"Mozilla\Firefox\Profiles", false, "firefox.exe"),
    ("Zen", r"zen\Profiles", false, "zen.exe"),
];
fn cache_owner(local: &Path, path: &Path) -> Option<&'static str> {
    for &(_, dir, chromium, exe) in BROWSERS {
        let Ok(relative) = path.strip_prefix(local.join(dir)) else {
            continue;
        };
        let mut parts = relative.iter();
        let profile = parts.next()?.to_str()?;
        let first = parts.next()?.to_str()?;
        let second = parts.next()?.to_str()?;
        let file = parts.next()?.to_str()?;
        let valid = if chromium {
            chromium_profile(profile) && first == "Cache" && second == "Cache_Data"
        } else {
            !matches!(profile, "." | "..") && first == "cache2" && second == "entries"
        };
        if valid && parts.next().is_none() && cache_file(file, chromium) {
            return Some(exe);
        }
    }
    None
}
fn active_browsers() -> BTreeSet<&'static str> {
    let processes = crate::games::play::processes();
    BROWSERS
        .iter()
        .filter_map(|&(_, _, _, exe)| {
            processes
                .as_ref()
                .map_or(true, |list| {
                    list.iter().any(|(_, name)| name.eq_ignore_ascii_case(exe))
                })
                .then_some(exe)
        })
        .collect()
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
    Analysis(u64),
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
                    if matches!(mode, Mode::Temp | Mode::Analysis(_)) {
                        dirs.push(path);
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                let mut identity = None;
                if let Mode::Analysis(minimum) = mode {
                    if meta.len() < minimum {
                        continue;
                    }
                } else {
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

fn cleanup_id(f: &Item) -> String {
    let mut sha = Sha256::new();
    if let Some(Identity(volume, hi, lo)) = f.identity {
        for n in [volume, hi, lo] {
            sha.update(n.to_le_bytes())
        }
    }
    for n in [
        f.meta.creation_time(),
        f.meta.last_write_time(),
        f.meta.len(),
    ] {
        sha.update(n.to_le_bytes())
    }
    sha.update(f.path.as_os_str().as_encoded_bytes());
    format!("{:x}", sha.finalize())[..24].to_owned()
}
#[derive(Default)]
struct CleanupSelection<'a> {
    only: Option<BTreeSet<&'a str>>,
    snapshot: Option<&'a str>,
    json: bool,
}
fn cleanup_digest(mut ids: Vec<String>) -> String {
    ids.sort_unstable();
    let mut digest = Sha256::new();
    for id in ids {
        digest.update(id.as_bytes());
    }
    format!("{:x}", digest.finalize())
}
fn cleanup(
    local: &Path,
    browsers: bool,
    details: bool,
    apply: bool,
    days: u32,
    selected: &[&str],
    selection: CleanupSelection<'_>,
) -> Result<(), String> {
    let cutoff = SystemTime::now() - Duration::from_secs(u64::from(days) * 86400);
    let mut groups = Vec::new();
    for (id, dir, name, mode) in [
        ("temp", "Temp", "Geçici dosyalar", Mode::Temp),
        ("dumps", "CrashDumps", "Çökme dökümleri", Mode::Dump),
        ("directx", "D3DSCache", "DirectX önbelleği", Mode::Temp),
    ] {
        if !selected.contains(&id) {
            continue;
        }
        let mut scan = Scan::default();
        scan.walk(local.join(dir), mode, cutoff);
        groups.push((name.to_owned(), scan));
    }
    if browsers {
        for &(name, dir, chromium, _) in BROWSERS {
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
    if let Some(mut wanted) = selection.only {
        for (_, scan) in &mut groups {
            scan.files.retain(|f| wanted.remove(cleanup_id(f).as_str()));
        }
        if !wanted.is_empty() {
            return Err(
                "Seçili dosyalardan biri değişti veya artık uygun değil. Yeniden tarayın.".into(),
            );
        }
    }
    let mut active = if browsers {
        active_browsers()
    } else {
        BTreeSet::new()
    };
    if selection.json {
        let mut report = Report {
            volumes: volumes(),
            active: active.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        for (name, scan) in groups {
            report.skipped += scan.skipped;
            for f in scan.files {
                let enabled = allowed_target(local, &f.path)
                    || cache_owner(local, &f.path).is_some_and(|exe| !active.contains(exe));
                report.files.push(Candidate {
                    id: cleanup_id(&f),
                    group: name.clone(),
                    path: f.path.to_string_lossy().into_owned(),
                    bytes: f.meta.len(),
                    modified: DateTime::<Local>::from(
                        f.meta.modified().map_err(|e| e.to_string())?,
                    )
                    .timestamp(),
                    enabled,
                });
            }
        }
        report.files.sort_unstable_by_key(|f| Reverse(f.bytes));
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if selection.snapshot.is_some() {
        let digest = cleanup_digest(
            groups
                .iter()
                .flat_map(|(_, s)| s.files.iter().map(cleanup_id))
                .collect(),
        );
        if apply && selection.snapshot != Some(digest.as_str()) {
            return Err(
                "Dosya listesi önizlemeden sonra değişti. Hiçbir dosya silinmedi. Yeniden tarayın."
                    .into(),
            );
        }
        if !apply {
            println!("Önizleme özeti • {digest}");
        }
    }
    let mut shown = 0;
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
        if selection.snapshot.is_some() && !apply {
            for f in scan.files.iter().take(100 - shown) {
                println!("  {} • {}", f.path.display(), size(f.meta.len()));
                shown += 1;
            }
        } else if details {
            for f in &scan.files {
                if allowed_target(local, &f.path) {
                    println!(
                        "  {} • {} • {}",
                        cleanup_id(f),
                        f.path.display(),
                        size(f.meta.len())
                    );
                } else {
                    println!(
                        "  Salt okunur • {} • {}",
                        f.path.display(),
                        size(f.meta.len())
                    );
                }
            }
        }
    }
    println!(
        "{days} günden eski {count} dosya • {} • {skipped} öğe atlandı",
        size(total)
    );
    if !apply {
        if selection.snapshot.is_some() && count > shown {
            println!(
                "{} dosya daha. Tam listeyi seçim ekranında inceleyin.",
                count - shown
            );
        }
        if browsers && selection.snapshot.is_some() {
            println!("Açık tarayıcıların önbellekleri atlanır.");
        }
        println!("Salt okunur tarama");
        return Ok(());
    }
    if count == 0 {
        return Ok(());
    }
    let (mut log, _) = new_log("CleanupHistory")?;
    let mut result = History {
        time: Local::now().to_rfc3339(),
        days: days as i32,
        groups: Vec::new(),
        deleted: 0,
        bytes: 0,
        skipped: 0,
    };
    let mut checked_at = std::time::Instant::now();
    for (group, scan) in groups {
        if !scan.files.is_empty() {
            result.groups.push(group);
        }
        for item in scan.files {
            if browsers && checked_at.elapsed() >= Duration::from_millis(500) {
                active.extend(active_browsers());
                checked_at = std::time::Instant::now();
            }
            if delete_candidate(local, &item, cutoff, browsers.then_some(&active)).is_some() {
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

fn delete_candidate(
    local: &Path,
    item: &Item,
    cutoff: SystemTime,
    browsers: Option<&BTreeSet<&str>>,
) -> Option<()> {
    if !allowed_target(local, &item.path) {
        let exe = cache_owner(local, &item.path)?;
        if browsers?.contains(exe) {
            return None;
        }
    }
    if !safe_dir(item.path.parent()?)
        || item.meta.created().ok()? >= cutoff
        || item.meta.modified().ok()? >= cutoff
    {
        return None;
    }
    let (file, _) = checked_open(&item.path, &item.meta, Access::Delete(item.identity?))?;
    // SAFETY: FileDispositionInfo takes a FILE_DISPOSITION_INFO. No second path lookup
    // after verifying the identity, attributes, timestamps and number of links.
    let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&delete).cast(),
            std::mem::size_of_val(&delete) as u32,
        )
    };
    (ok != 0).then_some(())
}

fn category(path: &Path) -> &'static str {
    match path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mpeg" => "video",
        "flac" | "mp3" | "wav" | "aac" | "ogg" | "m4a" | "opus" => "audio",
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "bmp" | "tiff" | "raw" => "image",
        "zip" | "7z" | "rar" | "gz" | "tar" | "xz" | "iso" | "cab" => "archive",
        "pdf" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" => "document",
        _ => "other",
    }
}
#[derive(Serialize)]
struct Usage {
    directory: bool,
    name: String,
    path: String,
    bytes: u64,
}
fn summarize(root: &Path, items: &[Item]) -> Vec<Usage> {
    let mut dirs = BTreeMap::new();
    for f in items {
        if let Ok(rel) = f.path.strip_prefix(root)
            && let Some(first) = rel.iter().next()
        {
            let entry = dirs
                .entry(first)
                .or_insert((0u64, rel.components().count() > 1));
            entry.0 = entry.0.saturating_add(f.meta.len());
        }
    }
    let mut result: Vec<_> = dirs
        .into_iter()
        .map(|(name, (bytes, directory))| Usage {
            directory,
            name: name.to_string_lossy().into_owned(),
            path: root.join(name).display().to_string(),
            bytes,
        })
        .collect();
    result.sort_by_key(|x| Reverse(x.bytes));
    result
}
fn export_row(csv: &mut Option<csv::Writer<File>>, group: usize, f: &Item) -> Result<(), String> {
    if let Some(w) = csv {
        // Paths always start with a verified local drive letter; no filename-only
        // cells that could become formulas when opened in a spreadsheet.
        w.serialize((
            group,
            f.path.display().to_string(),
            f.meta.len(),
            category(&f.path),
            f.meta.last_write_time(),
        ))
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn analyze(cmd: &str, dir: &str, args: &[String]) -> Result<(), String> {
    if dir.is_empty() || dir.starts_with("--") {
        return Err("Klasör yolu gerekli.".into());
    }
    let mut minimum = None;
    let (mut search, mut kind, mut order, mut output, mut json) =
        (String::new(), "all", "largest", None, false);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--json" && !json {
            json = true;
            continue;
        }
        let value = it
            .next()
            .filter(|v| !v.is_empty() && !v.starts_with("--"))
            .ok_or("Seçenek değeri gerekli.")?
            .as_str();
        match flag.as_str() {
            "--min-mib" if minimum.is_none() => {
                minimum = Some(
                    value
                        .parse::<u64>()
                        .ok()
                        .and_then(|n| n.checked_mul(1024 * 1024))
                        .ok_or("Geçersiz dosya boyutu.")?,
                )
            }
            "--search" => search = value.to_lowercase(),
            "--category"
                if matches!(
                    value,
                    "all" | "video" | "audio" | "image" | "archive" | "document" | "other"
                ) =>
            {
                kind = value
            }
            "--sort"
                if cmd == "--large"
                    && matches!(
                        value,
                        "largest" | "smallest" | "newest" | "oldest" | "extension"
                    ) =>
            {
                order = value
            }
            "--export" if cmd != "--map" && output.is_none() => output = Some(value),
            _ => return Err(format!("Geçersiz seçenek: {flag} {value}")),
        }
    }
    if json && output.is_some() {
        return Err("JSON raporu ile CSV dışa aktarımı birlikte kullanılamaz.".into());
    }
    let root = local_path(Path::new(dir))?;
    let mut scan = Scan::default();
    scan.walk(
        root.clone(),
        Mode::Analysis(minimum.unwrap_or(0)),
        SystemTime::now(),
    );
    scan.files.retain(|f| {
        (kind == "all" || category(&f.path) == kind)
            && (search.is_empty()
                || f.path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&search))
    });
    match order {
        "smallest" => scan.files.sort_by_key(|f| f.meta.len()),
        "newest" => scan
            .files
            .sort_by_key(|f| Reverse(f.meta.last_write_time())),
        "oldest" => scan.files.sort_by_key(|f| f.meta.last_write_time()),
        "extension" => scan.files.sort_by_cached_key(|f| {
            f.path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        }),
        _ => {}
    }
    if json && cmd != "--map" {
        use crate::file_report::{Report, Row};
        let mut report = Report {
            skipped: scan.skipped,
            ..Default::default()
        };
        let row = |f: &Item, group| Row {
            path: f.path.to_string_lossy().into_owned(),
            bytes: f.meta.len(),
            category: category(&f.path).into(),
            modified: f.meta.last_write_time(),
            group,
        };
        if cmd == "--duplicates" {
            let (groups, skipped) = duplicate_groups(&scan.files);
            report.unreadable = skipped;
            for (i, mut group) in groups.into_iter().enumerate() {
                group.sort_by_key(|item| Reverse(item.meta.last_write_time()));
                report
                    .files
                    .extend(group.into_iter().map(|f| row(f, i + 1)));
            }
        } else {
            report.files = scan.files.iter().map(|f| row(f, 0)).collect();
        }
        return serde_json::to_writer(std::io::stdout().lock(), &report).map_err(|e| e.to_string());
    }
    let mut csv = if let Some(path) = output {
        let mut w = csv::Writer::from_writer(File::create_new(path).map_err(|e| e.to_string())?);
        w.write_record([
            "Group",
            "Path",
            "Bytes",
            "Category",
            "ModifiedWindowsFileTime",
        ])
        .map_err(|e| e.to_string())?;
        Some(w)
    } else {
        None
    };
    match cmd {
        "--map" => {
            let rows = summarize(&root, &scan.files);
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&rows).map_err(|e| e.to_string())?
                );
                return Ok(());
            }
            for row in rows {
                println!("{} • {}", size(row.bytes), row.path)
            }
        }
        "--duplicates" => {
            let (groups, skipped) = duplicate_groups(&scan.files);
            for (idx, g) in groups.iter().enumerate() {
                println!(
                    "{} kopya • Her biri {} • Fazladan {}",
                    g.len(),
                    size(g[0].meta.len()),
                    size(extra(g))
                );
                for f in g {
                    println!("  {}", f.path.display());
                    export_row(&mut csv, idx + 1, f)?;
                }
            }
            println!(
                "{} grup • {skipped} dosya karşılaştırılamadı.",
                groups.len()
            );
        }
        _ => {
            for f in &scan.files {
                println!("{} • {}", size(f.meta.len()), f.path.display());
                export_row(&mut csv, 0, f)?;
            }
        }
    }
    if let Some(mut writer) = csv {
        writer.flush().map_err(|e| e.to_string())?
    }
    println!(
        "{} dosya • {} öğe atlandı • Salt okunur tarama",
        scan.files.len(),
        scan.skipped
    );
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    if let [cmd, dir, opts @ ..] = args
        && matches!(cmd.as_str(), "--large" | "--duplicates" | "--map")
    {
        return analyze(cmd, dir, opts);
    }
    if matches!(args,[s]if s=="--history") {
        return history(&local_data()?);
    }
    let mut json = false;
    let mut input = String::new();
    if args.windows(2).any(|pair| pair == ["--only", "-"]) {
        std::io::stdin()
            .take(16 * 1024 * 1024 + 1)
            .read_to_string(&mut input)
            .map_err(|e| e.to_string())?;
        if input.len() > 16 * 1024 * 1024 {
            return Err("Seçim çok büyük. Daha dar filtre seçin.".into());
        }
    }
    let (mut clean, mut yes, mut preview, mut details, mut browsers) =
        (false, false, false, false, false);
    let (mut days, mut selected) = (None, None);
    let mut only = None;
    let mut snapshot = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--json" if !json => json = true,
            "--clean" if !clean => clean = true,
            "--snapshot" if snapshot.is_none() => {
                snapshot = Some(it.next().ok_or("Önizleme özeti gerekli.")?.as_str())
            }
            "--yes" if !yes => yes = true,
            "--dry-run" if !preview => preview = true,
            "--details" if !details => details = true,
            "--browsers" if !browsers => browsers = true,
            "--days" if days.is_none() => {
                days = Some(match it.next().map(String::as_str) {
                    Some("7") => 7,
                    Some("14") => 14,
                    Some("30") => 30,
                    _ => return Err("7, 14 veya 30 gün seçin.".into()),
                })
            }
            "--only" if only.is_none() => {
                let value = it.next().ok_or("Dosya kimliği gerekli.")?;
                let ids: BTreeSet<_> = if value == "-" {
                    input.trim()
                } else {
                    value.as_str()
                }
                .split(',')
                .collect();
                if ids
                    .iter()
                    .any(|s| s.len() != 24 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return Err("Dosyaları --details listesinden seçin.".into());
                }
                only = Some(ids)
            }
            "--groups" if selected.is_none() => {
                let parts: Vec<_> = it.next().ok_or("Grup seçin.")?.split(',').collect();
                if parts
                    .iter()
                    .any(|v| !matches!(*v, "temp" | "dumps" | "directx"))
                {
                    return Err("Geçerli gruplar: temp,dumps,directx".into());
                }
                selected = Some(parts)
            }
            _ => return Err(format!("Geçersiz seçenek: {flag}")),
        }
    }
    if let Some(value) = snapshot
        && !(clean
            && (preview && value == "new"
                || yes && value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())))
    {
        return Err("Önizleme özeti geçersiz.".into());
    }
    if clean != (yes || preview)
        || (yes && preview)
        || (json && (clean || details || only.is_some()))
    {
        return Err("Temizlik için --clean ile --dry-run veya --yes gerekli. --json yalnızca tarama içindir.".into());
    }
    if clean && browsers && (only.is_none() || snapshot.is_none()) {
        return Err("Tarayıcı önbelleği için dosya seçimi ve doğrulanmış önizleme gerekli.".into());
    }
    if yes && !input.is_empty() && snapshot.is_none() {
        return Err("Seçim için önizleme özeti gerekli.".into());
    }
    let root = local_data()?;
    if !json {
        for Volume { root, total, free } in volumes() {
            let pct = total.saturating_sub(free) as f64 * 100. / total as f64;
            println!(
                "{root}   %{pct:.0} dolu   •   {} boş / {}",
                size(free),
                size(total)
            );
        }
    }
    cleanup(
        &root,
        browsers,
        details,
        yes,
        days.unwrap_or(14),
        selected.as_deref().unwrap_or(&["temp", "dumps", "directx"]),
        CleanupSelection {
            only,
            snapshot,
            json,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshots_cover_candidates_independent_of_enumeration_order() {
        let a = "a".repeat(24);
        let b = "b".repeat(24);
        let digest = cleanup_digest(vec![a.clone(), b.clone()]);
        assert_eq!(digest, cleanup_digest(vec![b, a.clone()]));
        assert_ne!(digest, cleanup_digest(vec![a]));
        assert!(
            run(&[
                "--clean".into(),
                "--yes".into(),
                "--snapshot".into(),
                "new".into()
            ])
            .is_err()
        );
    }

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
            vec!["--clean", "--yes", "--groups", "temp,"],
            vec!["--clean", "--yes", "--groups", "downloads"],
            vec!["--clean", "--yes", "--days", "0"],
            vec!["--clean", "--yes", "--yes"],
            vec!["--clean", "--days", "14"],
            vec!["--clean", "--yes", "--only", ""],
            vec!["--clean", "--yes", "--only", "../test"],
        ] {
            assert!(run(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }

    #[test]
    fn filters_and_export_options() {
        assert_eq!(category(Path::new("örnek.MP4")), "video");
        assert_eq!(category(Path::new("a.txt.exe")), "other");
        assert_eq!(category(Path::new("a.zip")), "archive");
        assert!(analyze("--duplicates", ".", &["--sort".into(), "newest".into()]).is_err());
        assert!(analyze("--large", ".", &["--export".into(), "--yes".into()]).is_err());
    }

    #[test]
    fn sizes() {
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1536), "1,5 KiB");
        assert_eq!(size(1 << 30), "1,0 GiB");
    }

    #[test]
    fn short_names_preserve_handle_identity_and_reject_another_file() {
        let dir = std::env::temp_dir().join(format!("WinOpt Alias Test {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = dir.join("example long filename.bin");
        let b = dir.join("different~name.bin");
        fs::write(&a, b"same").unwrap();
        fs::write(&b, b"same").unwrap();
        let long: Vec<u16> = a.as_os_str().encode_wide().chain([0]).collect();
        let mut short = vec![0u16; 32768];
        // SAFETY: long is terminated and short owns the advertised buffer.
        let n = unsafe { GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), short.len() as u32) }
            as usize;
        assert!(n > 0 && n < short.len());
        let alias = PathBuf::from(std::ffi::OsString::from_wide(&short[..n]));
        let file = File::open(&a).unwrap();
        let id = identity(&file, &a).unwrap();
        assert!(identity(&file, &alias) == Some(id));
        assert!(identity(&file, &b).is_none());
        assert!(identity(&File::open(&b).unwrap(), &b).is_some());
        drop(file);
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn isolated_cleanup_rechecks_files_and_browser_ownership() {
        let root = std::env::temp_dir().join(format!(
            "winopt-clean-{}-{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        let dir = root.join("Temp");
        fs::create_dir(&dir).unwrap();
        let temp = dir.join("test.tmp");
        let cache =
            root.join(r"Google\Chrome\User Data\Profile 2\Cache\Cache_Data\0123456789abcdef_0");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        let make = |path: &Path| {
            fs::write(path, b"test").unwrap();
            let meta = fs::metadata(path).unwrap();
            let (_, id) = checked_open(path, &meta, Access::Inspect).unwrap();
            Item {
                path: path.to_owned(),
                meta,
                identity: Some(id),
            }
        };
        let old = make(&temp);
        let browser = make(&cache);
        let cutoff = SystemTime::now() + Duration::from_secs(3600);
        assert!(delete_candidate(&root, &old, SystemTime::UNIX_EPOCH, None).is_none());
        fs::write(&temp, b"changed").unwrap();
        assert!(delete_candidate(&root, &old, cutoff, None).is_none());
        assert_eq!(fs::read(&temp).unwrap(), b"changed");
        assert!(delete_candidate(&root, &browser, cutoff, None).is_none());
        assert!(
            delete_candidate(
                &root,
                &browser,
                cutoff,
                Some(&BTreeSet::from(["chrome.exe"]))
            )
            .is_none()
        );
        assert!(cache.is_file());
        assert!(cache_owner(&root, &cache.with_file_name("Cookies")).is_none());
        assert!(
            cache_owner(
                &root,
                &root.join(r"Google\Chrome\User Data\Other\Cache\Cache_Data\0123456789abcdef_0")
            )
            .is_none()
        );
        assert!(delete_candidate(&root, &browser, cutoff, Some(&BTreeSet::new())).is_some());
        assert!(!cache.exists());
        let new = make(&temp);
        assert!(delete_candidate(&root, &new, cutoff, None).is_some());
        assert!(!temp.exists());
        fs::remove_dir_all(&root).unwrap();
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
        scan.walk(path.clone(), Mode::Analysis(0), SystemTime::now());
        let map = summarize(&path, &scan.files);
        assert!(map.iter().any(|row| row.name == "a"
            && row.bytes == 3
            && Path::new(&row.path) == path.join("a")));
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
