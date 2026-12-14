//! A profile contains only catalog IDs. A settings image contains HKCU values
//! keyed by the original WinOpt labels. Neither format supplies executable actions.
use crate::{catalog, engine};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, fs,
    io::{self, Read},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::MoveFileW,
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    },
};

type Result<T> = std::result::Result<T, String>;

#[path = "presets.rs"]
mod presets;
use presets::{PRESETS, Profile};
fn profile(name: &str) -> Result<&'static Profile> {
    let key = name.trim().replace('İ', "i").to_lowercase();
    PRESETS
        .iter()
        .find(|p| p.key == key || p.title.to_lowercase() == key)
        .ok_or_else(|| format!("Bilinmeyen profil: {name}"))
}

fn recommend(battery: bool, bytes: u64) -> &'static Profile {
    if battery {
        &PRESETS[4]
    } else if (1..=8 * 1024 * 1024 * 1024u64).contains(&bytes) {
        &PRESETS[3]
    } else {
        &PRESETS[0]
    }
}

fn show(p: &Profile) {
    println!(
        "{} • {} • {}\n  {}",
        p.key,
        p.title,
        p.description,
        p.ids.join(", ")
    );
}

fn args_for(ids: &[String]) -> Result<Vec<String>> {
    resolve_selection(ids).map(|(args, _)| args)
}
fn resolve_selection(ids: &[String]) -> Result<(Vec<String>, Vec<Value>)> {
    if ids.is_empty()
        || ids
            .iter()
            .any(|id| id.is_empty() || id.contains(',') || id.starts_with('-') || id.trim() != id)
    {
        return Err("Profil yalnızca eksiksiz ayar kimlikleri içermelidir.".into());
    }
    let args = vec!["--only".into(), ids.join(",")];
    #[cfg(test)]
    let selected = catalog::load_for_apply(&[
        "--catalog-dir".to_owned(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../catalogs")
            .to_string_lossy()
            .into_owned(),
        args[0].clone(),
        args[1].clone(),
    ])?;
    #[cfg(not(test))]
    let selected = catalog::load_for_apply(&args)?;
    validate_selection(&selected, ids)?;
    Ok((args, selected))
}

fn validate_selection(selected: &[Value], ids: &[String]) -> Result<()> {
    let valid: HashSet<_> = selected.iter().filter_map(|t| t["id"].as_str()).collect();
    if selected.is_empty() || ids.iter().any(|id| !valid.contains(id.as_str())) {
        return Err("Profilde bilinmeyen ayar var.".into());
    }
    let mut groups = HashSet::new();
    let mut types = HashSet::new();
    for t in selected {
        if let Some(group) = t["exclusiveGroup"].as_str()
            && !groups.insert(group)
        {
            return Err(format!("Aynı gruptan iki ayar seçilemez: {group}"));
        }
        for a in t["actions"].as_array().ok_or("Eylemler eksik")? {
            types.insert(a["type"].as_str().ok_or("Eylem türü eksik")?);
        }
    }
    if types.contains("powerPlan") && types.contains("powerSetting") {
        return Err("Güç planını ve süre ayarlarını ayrı uygulayın.".into());
    }
    Ok(())
}

pub(crate) fn preset_ids(name: &str) -> Result<Vec<String>> {
    Ok(profile(name)?.ids.iter().map(|id| id.to_string()).collect())
}

pub(crate) fn suggestions(name: &str, report: &mut crate::advice::Advice) -> Result<()> {
    let p = profile(name)?;
    report.key = p.key.into();
    report.title = p.title.into();
    report.description = p.description.into();
    let (_, selected) = resolve_selection(&preset_ids(name)?)?;
    engine::suggestions(&selected, report)
}
fn execute(ids: Vec<String>, preview: bool, yes: bool) -> Result<()> {
    let mut args = args_for(&ids)?;
    args.push("--details".into());
    if preview {
        args.push("--dry-run".into());
    }
    if yes {
        args.push("--yes".into());
    }
    engine::run("apply", &args)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    const MAX: u64 = 4 * 1024 * 1024;
    let mut data = String::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX + 1).read_to_string(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX {
        return Err("JSON dosyası 4 MiB sınırını aşıyor.".into());
    }
    serde_json::from_str(data.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Geçersiz JSON: {e}"))
}

fn unique() -> String {
    format!(
        "{}-{}",
        Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    )
}

fn save<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    if path.file_name().is_none() || path.as_os_str().is_empty() {
        return Err("Dosya adı eksik".into());
    }
    let tmp = path.with_extension(format!("{}.tmp", unique()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, data).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        // SAFETY: Both paths are NUL-terminated and remain alive through this call.
        // MoveFileW refuses to overwrite an existing export.
        if unsafe { MoveFileW(wide(&tmp).as_ptr(), wide(path).as_ptr()) } == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    println!("Kaydedildi • {}", path.display());
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Image {
    time: String,
    values: BTreeMap<String, Value>,
}

fn folder() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LocalAppData bulunamadı")?)
            .join(r"WinOpt\Settings"),
    )
}

fn backup_path() -> Result<PathBuf> {
    let dir = folder()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(format!("{}.json", unique())))
}

fn entries(tweaks: &[Value]) -> BTreeMap<String, Value> {
    let mut entries = BTreeMap::new();
    let mut seen = HashSet::new();
    for t in tweaks {
        for action in t["actions"].as_array().into_iter().flatten() {
            let path = action["path"].as_str().unwrap_or_default();
            if action["type"] != "registry"
                || action.get("forEach").is_some()
                || !path.to_ascii_uppercase().starts_with("HKCU\\")
            {
                continue;
            }
            let name = action["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("(Varsayılan)");
            let label = format!(r"{path}\{name}");
            if seen.insert(label.to_lowercase()) {
                let mut a = action.clone();
                if let Some(map) = a.as_object_mut() {
                    map.remove("removeKeyOnRevert");
                }
                entries.insert(label, a);
            }
        }
    }
    entries
}

fn capture(entries: &BTreeMap<String, Value>) -> Result<Image> {
    if entries.is_empty() {
        return Err("Yedeklenecek kullanıcı ayarı yok.".into());
    }
    let mut values = BTreeMap::new();
    for (label, action) in entries {
        values.insert(label.clone(), engine::detect(action)?.1);
    }
    Ok(Image {
        time: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        values,
    })
}

fn list_backups(json: bool) -> Result<()> {
    use crate::backup_report::{Backup, List};
    let dir = folder()?;
    let mut list = List::default();
    if dir.try_exists().map_err(|e| e.to_string())? {
        for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let path = item.map_err(|e| e.to_string())?.path();
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            if let Ok(image) = read_json::<Image>(&path)
                && !image.values.is_empty()
                && let Ok(time) = DateTime::parse_from_rfc3339(&image.time)
            {
                list.items.push(Backup {
                    time: time
                        .with_timezone(&Utc)
                        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
                    count: image.values.len(),
                    path: path.display().to_string(),
                });
            } else {
                list.skipped += 1
            }
        }
    }
    list.items
        .sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.path.cmp(&b.path)));
    if json {
        println!(
            "{}",
            serde_json::to_string(&list).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    if list.items.is_empty() {
        println!("Henüz yedek yok.");
    }
    for item in list.items {
        println!(
            "{} • {} kullanıcı ayarı • {}",
            item.time, item.count, item.path
        );
    }
    Ok(())
}

fn same(x: &Value, y: &Value) -> bool {
    (x["exists"] == false && y["exists"] == false) || x == y
}

fn validated_targets(
    entries: &BTreeMap<String, Value>,
    image: Image,
) -> Result<BTreeMap<String, Value>> {
    DateTime::parse_from_rfc3339(&image.time).map_err(|_| "Geçersiz yedek zamanı")?;
    if image.values.is_empty() {
        return Err("Yedek boş".into());
    }
    let lookup: HashMap<_, _> = entries
        .keys()
        .map(|label| (label.to_lowercase(), label))
        .collect();
    let mut targets = BTreeMap::new();
    for (key, mut target) in image.values {
        let label = *lookup
            .get(&key.to_lowercase())
            .ok_or_else(|| format!("Katalogda bulunmayan kullanıcı ayarı: {key}"))?;
        if targets.contains_key(label) {
            return Err(format!("Yinelenen ayar: {label}"));
        }
        match target["exists"].as_bool() {
            Some(true) => {
                engine::encode(&target)?;
                // The legacy context-menu tweak creates an empty InprocServer32 value.
                // Never let an imported settings file supply a COM server.
                if entries[label]["name"] == ""
                    && (target["kind"] != "String" || target["value"] != "")
                {
                    return Err("Özel kabuk bileşeni yedekten değiştirilemez.".into());
                }
            }
            Some(false) => {}
            None => return Err(format!("Eksik ayar: {label}")),
        }
        // Restore the named value only. Never remove parent keys during import.
        target["keyExisted"] = Value::Bool(true);
        targets.insert(label.clone(), target);
    }
    Ok(targets)
}

fn state(v: &Value) -> String {
    if v["exists"] == false {
        return "Değer yok".into();
    }
    format!("{}  {}", v["kind"].as_str().unwrap_or("?"), v["value"])
}
fn fingerprint(image: &Image, before: &Image) -> Result<String> {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(&(image, &before.values)).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
enum Restore<'a> {
    Preview,
    Compare,
    Unconfirmed,
    Commit(Option<&'a str>),
}
fn restore(path: &Path, mode: Restore<'_>) -> Result<()> {
    restore_values(path, mode, &entries(&catalog::load(&[])?), backup_path)
}
fn restore_values(
    path: &Path,
    mode: Restore<'_>,
    entries: &BTreeMap<String, Value>,
    backup_path: impl FnOnce() -> Result<PathBuf>,
) -> Result<()> {
    let image: Image = read_json(path)?;
    let before = capture(entries)?;
    let digest = fingerprint(&image, &before)?;
    if let Restore::Commit(Some(expected)) = mode
        && expected != digest
    {
        return Err("Yedek veya kullanıcı ayarları değişti. Yeniden karşılaştırın.".into());
    }
    let time = image.time.clone();
    let targets = validated_targets(entries, image)?;
    let changes: Vec<_> = targets
        .iter()
        .filter(|(key, target)| !same(&before.values[*key], target))
        .collect();
    if matches!(mode, Restore::Compare) {
        use crate::backup_report::{Change, Comparison};
        let report = Comparison {
            time,
            total: targets.len(),
            digest,
            changes: changes
                .iter()
                .map(|(key, target)| Change {
                    key: (*key).clone(),
                    current: state(&before.values[*key]),
                    target: state(target),
                })
                .collect(),
        };
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    for (key, target) in &changes {
        println!("{key} • {} → {target}", before.values[*key]);
    }
    println!("{} kullanıcı ayarı değişecek.", changes.len());
    if matches!(mode, Restore::Preview) || changes.is_empty() {
        return Ok(());
    }
    if matches!(mode, Restore::Unconfirmed) {
        return Err("Önizlemeyi inceleyin, geri yüklemek için --yes kullanın.".into());
    }
    if capture(entries)?.values != before.values {
        return Err("Ayarlar değişti. Yeniden inceleyin.".into());
    }
    let backup = backup_path()?;
    save(&backup, &before)?;
    for (key, target) in changes {
        let a = &entries[key];
        if !same(&engine::detect(a)?.1, &before.values[key]) {
            return Err(format!("Ayar değişti, işlem durdu: {key}"));
        }
        engine::write(a, Some(target))?;
        if !same(&engine::detect(a)?.1, target) {
            return Err(format!("Geri yükleme doğrulanamadı: {key}"));
        }
        println!("GERİ YÜKLENDİ • {key}");
    }
    println!("Bazı ayarlar sonraki oturumda etkinleşir.");
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let argv: Vec<_> = args.iter().map(String::as_str).collect();
    match argv.as_slice() {
        []|["list"]=>{for p in PRESETS {show(p);}Ok(())}
        ["recommend"]=>{
            let mut status=SYSTEM_POWER_STATUS::default();
            let mut memory=MEMORYSTATUSEX{dwLength:size_of::<MEMORYSTATUSEX>() as u32,..Default::default()};
            // SAFETY: Both outputs are initialized structures of the required size.
            let battery=unsafe {GetSystemPowerStatus(&mut status)!=0 && status.BatteryFlag & 128==0};
            if unsafe {GlobalMemoryStatusEx(&mut memory)}==0 {return Err(io::Error::last_os_error().to_string());}
            show(recommend(battery,memory.ullTotalPhys));
            Ok(())
        }
        ["inspect",path]=>{
            let ids:Vec<String>=read_json(Path::new(path))?;
            args_for(&ids)?;
            println!("{}",serde_json::to_string(&ids).map_err(|e|e.to_string())?);
            Ok(())
        }
        ["review","--only",ids,"--snapshot","new"]=>{
            let (_,selected)=resolve_selection(&ids.split(',').map(String::from).collect::<Vec<_>>())?;
            engine::review_profile(selected)
        }
        ["preview","--only",ids,"--snapshot","new"]|["apply","--only",ids,"--yes","--snapshot",_]=>{
            let mut args=args_for(&ids.split(',').map(String::from).collect::<Vec<_>>())?;
            let flag=if argv[0]=="preview"{"--dry-run"}else{"--yes"};
            args.extend(["--details".into(),flag.into(),"--snapshot".into(),argv.last().unwrap().to_string()]);
            engine::run("apply",&args)
        }
        ["preview","--only",ids]=>execute(ids.split(',').map(String::from).collect(),true,false),
        ["apply","--only",ids,"--yes"]=>execute(ids.split(',').map(String::from).collect(),false,true),
        ["preview",name]=>execute(preset_ids(name)?,true,false),
        ["apply",name]|["apply",name,"--yes"]=>execute(preset_ids(name)?,false,argv.len()==3),
        ["export",path]|["export",path,_]|["export",path,"--only",_]=>{
            let ids=match argv.as_slice() {
                [_,_,"--only",s]=>s.split(',').map(|s|s.trim().to_owned()).collect(),
                [_,_,name]=>preset_ids(name)?,
                _=>preset_ids("dengeli")?,
            };
            args_for(&ids)?;
            save(Path::new(path),&ids)
        }
        ["preview-import",path]=>execute(read_json(Path::new(path))?,true,false),
        ["import",path]|["import",path,"--yes"]=>execute(read_json(Path::new(path))?,false,argv.len()==3),
        ["backup"]|["backup",_]=>{
            let image=capture(&entries(&catalog::load(&[])?))?;
            let path=match argv.get(1){Some(path)=>PathBuf::from(path),None=>backup_path()?};
            save(&path,&image)
        }
        ["backups"]|["backups","--json"]=>list_backups(argv.len()==2),
        ["diff",path]=>restore(Path::new(path),Restore::Preview),
        ["diff",path,"--json"]=>restore(Path::new(path),Restore::Compare),
        ["restore",path]=>restore(Path::new(path),Restore::Unconfirmed),
        ["restore",path,"--yes"]=>restore(Path::new(path),Restore::Commit(None)),
        ["restore",path,"--expected",key,"--yes"]=>restore(Path::new(path),Restore::Commit(Some(key))),
        _=>Err("profiles list | recommend | preview AD | apply AD --yes | export DOSYA [AD veya --only id1,id2] | preview-import DOSYA | import DOSYA --yes | backup [DOSYA] | backups | diff DOSYA | restore DOSYA --yes".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "Uses a private volatile test key and two temporary files"]
    fn restore_preserves_previous_values_and_rejects_stale_comparisons() -> Result<()> {
        use winreg::{RegKey, enums::*};
        struct Fixture {
            key: String,
            dir: PathBuf,
        }
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&self.key);
                for file in ["original.json", "before.json"] {
                    let _ = fs::remove_file(self.dir.join(file));
                }
                let _ = fs::remove_dir(&self.dir);
            }
        }
        let id = format!("WinOpt-Backup-Test-{}", unique());
        let dir = env::temp_dir().join(&id);
        fs::create_dir(&dir).unwrap();
        let key = format!(r"Software\{id}");
        let (reg, disposition) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_options_flags(
                &key,
                REG_OPTION_VOLATILE,
                KEY_ALL_ACCESS | KEY_WOW64_64KEY,
            )
            .unwrap();
        assert!(matches!(disposition, REG_CREATED_NEW_KEY));
        let fixture = Fixture { key, dir };
        let path = fixture.dir.join("original.json");
        let backup = fixture.dir.join("before.json");
        let action = |name: &str| json!({"type":"registry","path":format!(r"HKCU\{}",fixture.key),"name":name,"kind":"DWord","value":1});
        let entries = entries(&[json!({"actions":[action("existing"),action("new")]})]);
        reg.set_value("existing", &4u32).unwrap();
        let original = capture(&entries)?;
        save(&path, &original)?;
        reg.set_value("new", &11u32).unwrap();
        let stale = fingerprint(&original, &capture(&entries)?)?;
        reg.set_value("existing", &77u32).unwrap();
        let before = capture(&entries)?;
        let run = |key: &str| {
            restore_values(&path, Restore::Commit(Some(key)), &entries, || {
                Ok(backup.clone())
            })
        };
        assert!(run(&stale).unwrap_err().contains("değişti"));
        assert_eq!(capture(&entries)?.values, before.values);
        assert!(!backup.exists());
        let key = fingerprint(&original, &before)?;
        let mut changed: Image = read_json(&path)?;
        changed.time = "2001-01-01T00:00:00Z".into();
        assert_ne!(fingerprint(&changed, &before)?, key);
        run(&key)?;
        assert_eq!(read_json::<Image>(&backup)?.values, before.values);
        assert_eq!(capture(&entries)?.values, original.values);
        drop(reg);
        let dir = fixture.dir.clone();
        let key = fixture.key.clone();
        drop(fixture);
        assert!(!dir.exists());
        assert_eq!(
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(key)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
        Ok(())
    }
    #[test]
    fn profiles_resolve_against_bundled_catalogs() {
        for p in PRESETS {
            let ids = preset_ids(p.title).unwrap();
            assert!(args_for(&ids).is_ok(), "{}", p.title);
        }
        assert!(args_for(&[]).is_err());
        assert!(args_for(&["tips.off,widgets.off".into()]).is_err());
        assert!(args_for(&["missing".into()]).is_err());
        assert!(args_for(&["power.plan.balanced".into(), "power.display.dc.5".into()]).is_err());
    }
    #[test]
    fn battery_wins_over_low_memory() {
        assert_eq!(recommend(true, 1).key, "dizustu");
        assert_eq!(recommend(false, 8 << 30).key, "dusuk");
        assert_eq!(recommend(false, 0).key, "dengeli");
        assert_eq!(recommend(false, 16 << 30).key, "dengeli");
    }
    #[test]
    fn settings_are_scoped_and_import_cannot_create_registry_paths() {
        let a = json!({"type":"registry","path":"HKCU\\Test","name":"","kind":"String","value":"","removeKeyOnRevert":"HKCU\\Test"});
        let e = entries(&[
            json!({"actions":[a,a,{"type":"registry","path":"HKLM\\Test","name":"x"},
                {"type":"registry","path":"HKCU\\Other","name":"x","forEach":"physicalAdapter"}]}),
        ]);
        assert_eq!(e.len(), 1);
        let k = r"HKCU\Test\(Varsayılan)";
        assert!(e[k].get("removeKeyOnRevert").is_none());
        let image = |key: &str, t: Value| Image {
            time: Utc::now().to_rfc3339(),
            values: BTreeMap::from([(key.to_string(), t)]),
        };
        assert!(validated_targets(&e, image("bad", json!({"exists":false}))).is_err());
        assert!(
            validated_targets(
                &e,
                image(k, json!({"exists":true,"kind":"String","value":"unsafe"}))
            )
            .is_err()
        );
        let target =
            validated_targets(&e, image(k, json!({"exists":false,"keyExisted":false}))).unwrap();
        assert_eq!(target[k]["keyExisted"], true);
        assert!(same(
            &target[k],
            &json!({"exists":false,"keyExisted":false})
        ));
    }
}
