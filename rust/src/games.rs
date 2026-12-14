//! Read local launcher manifests without starting games or recursively scanning drives.
#[path = "play.rs"]
pub(crate) mod play;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, OpenOptions},
    io::{ErrorKind, Read},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    GetDriveTypeW, GetLogicalDrives,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY, REG_SZ},
};

const LIMIT: u64 = 1024 * 1024;
const GPU_KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
use crate::tweak_report::GPU_MODES as MODES;

struct Game {
    title: String,
    store: &'static str,
    folder: PathBuf,
    exe: Option<PathBuf>,
}

fn fixed(root: &Path) -> bool {
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: root is a NUL-terminated drive path.
    unsafe { GetDriveTypeW(wide.as_ptr()) == 3 }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
}
fn plain(part: Component<'_>) -> bool {
    matches!(part,Component::Normal(s) if s.to_str().is_some_and(valid_name))
}
fn safe_meta(m: &fs::Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) == 0
}

pub(crate) fn directory(input: &Path) -> Option<PathBuf> {
    let mut parts = input.components();
    if !matches!(parts.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || parts.next() != Some(Component::RootDir)
        || !parts.all(plain)
    {
        return None;
    }
    let path = std::path::absolute(input).ok()?;
    if !fixed(path.ancestors().last()?)
        || !path
            .ancestors()
            .all(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && safe_meta(&m)))
    {
        return None;
    }
    Some(path)
}
fn manifest(path: &Path) -> Option<String> {
    directory(path.parent()?)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || !safe_meta(&meta) || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::new();
    file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > LIMIT {
        return None;
    }
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    Some(text)
}

fn relative_exe(input: &Path) -> bool {
    input.components().all(plain)
        && input
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && input
            .file_stem()
            .is_some_and(|s| !s.to_string_lossy().trim().is_empty())
}

fn executable(folder: &Path, relative: &Path) -> Option<PathBuf> {
    if !relative_exe(relative) {
        return None;
    }
    let path = folder.join(relative);
    let parent = directory(path.parent()?)?;
    let path = parent.join(path.file_name()?);
    let m = fs::symlink_metadata(&path).ok()?;
    (m.is_file() && safe_meta(&m)).then_some(path)
}

fn single_exe(folder: &Path) -> Option<PathBuf> {
    let mut candidate = None;
    let mut seen = 0;
    for child in fs::read_dir(folder).ok()? {
        let entry = child.ok()?;
        let name = entry.file_name().into_string().ok()?;
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".exe") || !entry.file_type().ok()?.is_file() {
            continue;
        }
        seen += 1;
        if seen > 64 {
            return None;
        }
        if lower.starts_with("unins") || lower == "setup.exe" {
            continue;
        }
        if candidate.is_some() {
            return None;
        }
        candidate = Some(name);
    }
    executable(folder, Path::new(&candidate?))
}

// Parse only a pair of quoted VDF strings at the beginning of one line.
fn quoted(input: &str) -> Option<(String, &str)> {
    let text = input.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut it = text.char_indices();
    while let Some((index, c)) = it.next() {
        match c {
            '"' => return Some((out, &text[index + 1..])),
            '\\' => {
                let (_, next) = it.next()?;
                if !matches!(next, '\\' | '"') {
                    out.push('\\');
                }
                out.push(next);
            }
            _ => out.push(c),
        }
    }
    None
}
fn pairs(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.lines().filter_map(|line| {
        let (key, rest) = quoted(line)?;
        let (value, _) = quoted(rest)?;
        Some((key.to_ascii_lowercase(), value))
    })
}
fn steam_fields(text: &str) -> Option<(String, String)> {
    let (mut title, mut install) = (None, None);
    for (k, v) in pairs(text) {
        match k.as_str() {
            "name" if title.is_none() => title = Some(v),
            "installdir" if install.is_none() => install = Some(v),
            _ => (),
        }
        if title.is_some() && install.is_some() {
            break;
        }
    }
    Some((title?, install.filter(|s| valid_name(s))?))
}
fn steam(path: &Path) -> Option<Game> {
    let (title, install) = steam_fields(&manifest(path)?)?;
    let folder = directory(&path.parent()?.join("common").join(install))?;
    Some(Game {
        title,
        store: "Steam",
        exe: single_exe(&folder),
        folder,
    })
}
fn epic(path: &Path) -> Option<Game> {
    let doc: Value = serde_json::from_str(&manifest(path)?).ok()?;
    if doc["bIsIncompleteInstall"] == true || doc["bIsApplication"] == false {
        return None;
    }
    let folder = directory(Path::new(doc["InstallLocation"].as_str()?))?;
    let exe = match doc["LaunchExecutable"].as_str() {
        Some(s) if !s.trim().is_empty() => executable(&folder, Path::new(s)),
        _ => single_exe(&folder),
    };
    Some(Game {
        title: doc["DisplayName"].as_str()?.into(),
        store: "Epic Games",
        folder,
        exe,
    })
}

fn xbox_fields(text: &str) -> Option<(Option<String>, Vec<String>)> {
    // No external entities, DTDs or unbounded XML trees.
    if text.contains("<!DOCTYPE") {
        return None;
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: 32768,
    };
    let doc = roxmltree::Document::parse_with_options(text, options).ok()?;
    let title = doc
        .descendants()
        .find(|n| n.tag_name().name() == "ShellVisuals")
        .and_then(|n| n.attribute("DefaultDisplayName"))
        .filter(|s| !s.trim().is_empty() && !s.to_ascii_lowercase().starts_with("ms-resource:"))
        .map(str::to_owned);
    let names = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "Executable")
        .take(32)
        .filter_map(|n| n.attribute("Name"))
        .map(str::to_owned)
        .collect();
    Some((title, names))
}
fn xbox(path: &Path) -> Option<Game> {
    let folder = directory(&path.join("Content"))?;
    let mut title = path.file_name()?.to_str()?.to_owned();
    let config = folder.join("MicrosoftGame.config");
    let exe = if config.try_exists().ok()? {
        let (name, executables) = xbox_fields(&manifest(&config)?)?;
        if let Some(name) = name {
            title = name;
        }
        let mut candidates = BTreeMap::new();
        for name in executables {
            if let Some(exe) = executable(&folder, Path::new(&name)) {
                candidates.insert(exe.to_string_lossy().to_lowercase(), exe);
            }
        }
        if candidates.len() == 1 {
            candidates.into_values().next()
        } else {
            None
        }
    } else {
        Some(single_exe(&folder)?)
    };
    Some(Game {
        title,
        store: "Xbox",
        exe,
        folder,
    })
}

fn libraries(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut paths = BTreeMap::new();
    for root in roots.into_iter().take(8) {
        let Some(steam) = directory(&root) else {
            continue;
        };
        if paths.len() >= 32 {
            break;
        }
        paths.insert(steam.to_string_lossy().to_lowercase(), steam.clone());
        let Some(vdf) = manifest(&steam.join(r"steamapps\libraryfolders.vdf")) else {
            continue;
        };
        for (_, value) in pairs(&vdf)
            .filter(|(k, v)| {
                (k == "path" || (!k.is_empty() && k.bytes().all(|b| b.is_ascii_digit())))
                    && Path::new(v).is_absolute()
            })
            .take(128)
        {
            if paths.len() >= 32 {
                break;
            }
            if let Some(folder) = directory(Path::new(&value)) {
                paths.insert(folder.to_string_lossy().to_lowercase(), folder);
            }
        }
    }
    paths.into_values().collect()
}
fn discover() -> Vec<Game> {
    let mut roots = Vec::new();
    if let Some(folder) = env::var_os("ProgramFiles(x86)") {
        roots.push(PathBuf::from(folder).join("Steam"));
    }
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
        && let Ok(path) = key.get_value::<String, _>("SteamPath")
    {
        roots.push(path.into());
    }
    let mut games = Vec::new();
    let mut folders = HashSet::new();
    let mut remaining = 4096;
    let mut scan = |root: PathBuf,
                    limit: usize,
                    filter: fn(&str) -> bool,
                    parse: fn(&Path) -> Option<Game>| {
        if remaining == 0 || directory(&root).is_none() {
            return;
        }
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries
            .flatten()
            .filter(|e| filter(&e.file_name().to_string_lossy().to_ascii_lowercase()))
            .take(limit.min(remaining))
        {
            remaining -= 1;
            if let Some(mut game) = parse(&entry.path()) {
                game.title = game.title.trim().to_owned();
                if !game.title.is_empty()
                    && !game.title.chars().any(char::is_control)
                    && folders.insert(game.folder.to_string_lossy().to_lowercase())
                {
                    games.push(game);
                }
            }
        }
    };
    for lib in libraries(roots) {
        scan(
            lib.join("steamapps"),
            2048,
            |n| n.starts_with("appmanifest_") && n.ends_with(".acf"),
            steam,
        );
    }
    if let Some(root) = env::var_os("ProgramData") {
        scan(
            PathBuf::from(root).join(r"Epic\EpicGamesLauncher\Data\Manifests"),
            2048,
            |n| n.ends_with(".item"),
            epic,
        );
    }
    // SAFETY: GetLogicalDrives has no parameters.
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if mask & (1 << i) != 0 {
            scan(
                format!("{}:\\XboxGames", char::from(b'A' + i)).into(),
                512,
                |_| true,
                xbox,
            );
        }
    }
    games.sort_by_key(|g| (g.title.to_lowercase(), g.store));
    games
}

fn current_gpu(path: &str) -> Result<String, String> {
    let read = || {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(GPU_KEY, KEY_READ | KEY_WOW64_64KEY)?;
        key.get_raw_value(path)
    };
    let raw = match read() {
        Ok(value) => value,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(e.to_string()),
    };
    if raw.vtype != REG_SZ || raw.bytes.len() % 2 != 0 {
        return Err("Beklenmeyen GPU kayıt türü.".into());
    }
    let wide = raw
        .bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    let text = String::from_utf16(&wide).map_err(|e| e.to_string())?;
    let value = text.trim_end_matches('\0');
    if value.contains('\0') {
        return Err("GPU tercihi bozuk.".into());
    }
    Ok(value.to_owned())
}
fn is_gpu(field: &str) -> bool {
    field
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("gpupreference=")
}
fn gpu_mode(value: &str) -> Option<usize> {
    let mut fields = value.split(';').filter(|s| is_gpu(s));
    let Some(field) = fields.next() else {
        return Some(0);
    };
    if fields.next().is_some() {
        return None;
    }
    let mode = field.split_once('=')?.1.trim().parse::<usize>().ok()?;
    (mode < MODES.len()).then_some(mode)
}
pub(crate) fn merge(value: &str, mode: usize) -> String {
    let mut result = String::new();
    for field in value.split(';').filter(|s| !s.is_empty() && !is_gpu(s)) {
        result.push_str(field);
        result.push(';');
    }
    result.push_str(&format!("GpuPreference={mode};"));
    result
}
pub(crate) fn gpu_tweaks(input: &str) -> Result<Vec<Value>, String> {
    let path = Path::new(input);
    let exe = path
        .parent()
        .and_then(directory)
        .and_then(|p| executable(&p, Path::new(path.file_name()?)))
        .ok_or("Yerel bir sabit sürücüde mevcut bir .exe dosyası seçin.")?;
    let exe = exe.to_str().ok_or("Geçersiz oyun yolu.")?;
    let current = current_gpu(exe)?;
    let meta = fs::symlink_metadata(exe).map_err(|e| e.to_string())?;
    let mut cards = crate::tweak_report::gpu_cards(exe);
    for (mode, card) in cards.iter_mut().enumerate() {
        card["fileStamp"] = json!([
            meta.creation_time(),
            meta.last_write_time(),
            meta.file_size()
        ]);
        card["actions"] = json!([{"type":"registry","path":format!(r"HKCU\{GPU_KEY}"),"name":exe,
            "kind":"String","value":merge(&current,mode),"observed":current,"gpuMode":mode}]);
    }
    Ok(cards)
}

pub(crate) fn mode_matches(current: &str, mode: u64) -> bool {
    gpu_mode(current).is_some_and(|v| v as u64 == mode)
}

use crate::library::{Library, Row};
impl Library {
    pub fn merge(&mut self, title: String, exe: String, profile: Option<String>) {
        let key = exe.to_lowercase();
        if let Some(found) = self
            .rows
            .iter_mut()
            .find(|r| r.exe.as_ref().is_some_and(|s| s.to_lowercase() == key))
        {
            if profile.is_some() {
                found.profile = profile;
            }
            return;
        }
        let folder = std::path::Path::new(&exe)
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""))
            .display()
            .to_string();
        if let Some(found) = self.rows.iter_mut().find(|r| {
            r.exe.is_none()
                && r.title == title
                && std::path::Path::new(&key).starts_with(r.folder.to_lowercase())
        }) {
            found.exe = Some(exe);
            found.profile = profile;
            return;
        }
        self.rows.push(Row {
            title,
            folder,
            store: if profile.is_some() {
                "Kayıtlı"
            } else {
                "Elle"
            }
            .into(),
            exe: Some(exe),
            profile,
            gpu: None,
        });
    }
}
#[cfg(test)]
mod merge_tests {
    use super::*;
    #[test]
    fn merge_preserves_launcher_and_folder_boundaries() {
        let mut l = Library::default();
        l.rows.push(Row {
            title: "Test".into(),
            folder: r"C:\Test".into(),
            store: "Steam".into(),
            ..Default::default()
        });
        l.merge(
            "Test".into(),
            r"C:\Test2\x.exe".into(),
            Some("competitive".into()),
        );
        assert!(l.rows[0].exe.is_none());
        l.merge(
            "Test".into(),
            r"C:\Test\bin\x.exe".into(),
            Some("gaming".into()),
        );
        l.merge("X".into(), r"C:\TEST\bin\x.exe".into(), None);
        assert_eq!(l.rows.len(), 2);
        assert_eq!(l.rows[0].profile.as_deref(), Some("gaming"));
        assert_eq!(l.rows[0].store, "Steam");
    }
}

fn library(manual: Option<(&str, &str)>) -> Result<(), String> {
    let mut data = Library {
        rows: discover()
            .into_iter()
            .map(|g| Row {
                title: g.title,
                store: g.store.into(),
                folder: g.folder.display().to_string(),
                exe: g.exe.map(|p| p.display().to_string()),
                ..Default::default()
            })
            .collect(),
        warning: None,
    };
    match play::entries() {
        Ok(saved) => {
            for row in saved {
                data.merge(row.title, row.executable, Some(row.profile));
            }
        }
        Err(e) => data.warning = Some(format!("Kayıtlı profiller okunamadı • {e}")),
    }
    if let Some((path, title)) = manual {
        data.merge(title.into(), play::checked(path)?, None);
    }
    for row in &mut data.rows {
        row.gpu = row
            .exe
            .as_deref()
            .and_then(|path| current_gpu(path).ok())
            .and_then(|v| gpu_mode(&v));
    }
    data.rows.sort_by_cached_key(|r| r.title.to_lowercase());
    serde_json::to_writer(std::io::stdout().lock(), &data).map_err(|e| e.to_string())
}
pub fn run(args: &[String]) -> Result<(), String> {
    match args {
        [flag] if flag == "--json" => library(None),
        [flag, add, path, title] if flag == "--json" && add == "--manual" => {
            library(Some((path, title)))
        }
        [] => {
            let games = discover();
            println!("{} oyun • Steam, Epic Games ve Xbox", games.len());
            for game in games {
                println!(
                    "{} • {}\n  {}",
                    game.title,
                    game.store,
                    game.folder.display()
                );
                if let Some(exe) = game.exe {
                    let mode = current_gpu(&exe.to_string_lossy())
                        .ok()
                        .and_then(|v| gpu_mode(&v))
                        .map_or("Özel veya okunamıyor", |m| MODES[m]);
                    println!("  {} • GPU: {mode}", exe.display());
                } else {
                    println!("  Çalıştırılabilir dosyayı elle seçin.");
                }
            }
            Ok(())
        }
        [flag, path, mode, action, rest @ ..]
            if flag == "--gpu"
                && matches!(action.as_str(), "--dry-run" | "--yes")
                && (rest.is_empty() || matches!(rest,[s,_] if s=="--snapshot")) =>
        {
            if !matches!(mode.as_str(), "0" | "1" | "2") {
                return Err("GPU tercihi 0, 1 veya 2 olmalı.".into());
            }
            let mut apply = vec![
                "--catalog".into(),
                "gaming".into(),
                "--game-exe".into(),
                path.clone(),
                "--only".into(),
                format!("gaming.gpu.{mode}"),
                action.clone(),
                "--no-restore-point".into(),
            ];
            apply.extend_from_slice(rest);
            crate::engine::run("apply", &apply)
        }
        _ => play::run(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_paths_and_names() {
        let text = "\"Name\" \"Örnek Oyun\"\n\"installdir\" \"Demo\"";
        assert_eq!(
            steam_fields(text),
            Some(("Örnek Oyun".into(), "Demo".into()))
        );
        assert!(steam_fields(&text.replace("Demo", "../outside")).is_none());
        assert_eq!(
            pairs(r#""path" "C:\\Games""#).next().unwrap().1,
            r"C:\Games"
        );
    }
    #[test]
    fn stay_within_the_installation() {
        for path in [
            r"..\outside.exe",
            r"C:\evil.exe",
            r"\\server\x.exe",
            r"foo:bar.exe",
            "setup.cmd",
            r"bin\..\outside.exe",
        ] {
            assert!(!relative_exe(Path::new(path)));
        }
        assert!(relative_exe(Path::new(r"bin\demo.EXE")));
    }
    #[test]
    fn xbox_namespaces_and_dtd() {
        let config = r#"<Game xmlns="urn:test"><ExecutableList><Executable Name="bin/game.exe"/></ExecutableList>
            <ShellVisuals DefaultDisplayName="Demo"/></Game>"#;
        let (name, exe) = xbox_fields(config).unwrap();
        assert_eq!(name.as_deref(), Some("Demo"));
        assert_eq!(exe, ["bin/game.exe"]);
        assert!(xbox_fields("<!DOCTYPE Game><Game/>").is_none());
    }
    #[test]
    fn gpu_preserves_other_fields_and_requires_explicit_mode() {
        let current = "ABC=1; GpuPreference=1;gpuPreference=2;XYZ=2;";
        assert_eq!(gpu_mode(current), None);
        assert_eq!(merge(current, 2), "ABC=1;XYZ=2;GpuPreference=2;");
        assert_eq!(gpu_mode("XYZ=1;"), Some(0));
        assert_eq!(gpu_mode("GpuPreference=1;"), Some(1));
        assert!(run(&["--gpu".into(), "game.exe".into(), "2".into()]).is_err());
    }
}
