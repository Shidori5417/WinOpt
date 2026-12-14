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

struct Profile {
    key: &'static str,
    title: &'static str,
    description: &'static str,
    ids: &'static [&'static str],
}

const PRESETS: &[Profile] = &[
    Profile {
        key: "dengeli",
        title: "Dengeli",
        description: "Dengeli güç planı ve daha az öneri.",
        ids: &[
            "power.plan.balanced",
            "tips.off",
            "suggestions.settings.off",
        ],
    },
    Profile {
        key: "oyun",
        title: "Oyun",
        description: "Oyun Modu ve arka plan kaydı tercihleri.",
        ids: &[
            "gaming.mode.on",
            "gaming.backgroundrecording.off",
            "gaming.gamedvr.off",
        ],
    },
    Profile {
        key: "rekabetci",
        title: "Rekabetçi oyun",
        description: "Arka plan kaydını ve fare ivmesini kapatır. FPS artışı garanti edilmez.",
        ids: &[
            "gaming.mode.on",
            "gaming.backgroundrecording.off",
            "gaming.gamedvr.off",
            "mouse.acceleration.off",
            "perf.minimize.off",
        ],
    },
    Profile {
        key: "dusuk",
        title: "Düşük donanım",
        description: "Animasyonları ve şeffaflığı azaltır.",
        ids: &[
            "perf.minimize.off",
            "perf.taskbar.off",
            "perf.drag.outline",
            "appearance.transparency.off",
            "widgets.off",
        ],
    },
    Profile {
        key: "dizustu",
        title: "Dizüstü",
        description: "Etkin güç planında pilde ekran ve uyku sürelerini kısaltır.",
        ids: &[
            "power.display.dc.5",
            "power.sleep.dc.10",
            "appearance.transparency.off",
        ],
    },
    Profile {
        key: "gizlilik",
        title: "Gizlilik",
        description: "Çevrimiçi konuşma, yazma verileri ve kişiselleştirilmiş önerileri sınırlar.",
        ids: &[
            "speech.online.off",
            "typing.data.off",
            "tailored.off",
            "feedback.never",
            "recall.user.off",
        ],
    },
    Profile {
        key: "gelistirici",
        title: "Geliştirici",
        description: "Dosya uzantılarını, gizli öğeleri ve uzun yolları etkinleştirir.",
        ids: &[
            "explorer.extensions.show",
            "explorer.hidden.show",
            "system.longpaths",
            "taskbar.endtask",
        ],
    },
    Profile {
        key: "minimal",
        title: "Minimal Windows",
        description: "Araç takımları, ipuçları ve tanıtımları gizler. Uygulama kaldırmaz.",
        ids: &[
            "widgets.off",
            "tips.off",
            "welcome.off",
            "start.promos.off",
            "explorer.syncads.off",
            "suggestions.settings.off",
        ],
    },
];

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
    Ok(args)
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

fn preset_ids(name: &str) -> Result<Vec<String>> {
    Ok(profile(name)?.ids.iter().map(|id| id.to_string()).collect())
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

fn list_backups() -> Result<()> {
    let dir = folder()?;
    if !dir.try_exists().map_err(|e| e.to_string())? {
        println!("Henüz yedek yok.");
        return Ok(());
    }
    let mut items = Vec::new();
    for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = item.map_err(|e| e.to_string())?.path();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            && let Ok(image) = read_json::<Image>(&path)
            && !image.values.is_empty()
            && let Ok(time) = DateTime::parse_from_rfc3339(&image.time)
        {
            items.push((time, image.values.len(), path));
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.0));
    if items.is_empty() {
        println!("Henüz yedek yok.");
    }
    for (time, count, path) in items {
        println!("{time} • {count} kullanıcı ayarı • {}", path.display());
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

fn restore(path: &Path, preview: bool, yes: bool) -> Result<()> {
    let entries = entries(&catalog::load(&[])?);
    let targets = validated_targets(&entries, read_json(path)?)?;
    let before = capture(&entries)?;
    let changes: Vec<_> = targets
        .iter()
        .filter(|(key, target)| !same(&before.values[*key], target))
        .collect();
    for (key, target) in &changes {
        println!("{key} • {} → {target}", before.values[*key]);
    }
    println!("{} kullanıcı ayarı değişecek.", changes.len());
    if preview || changes.is_empty() {
        return Ok(());
    }
    if !yes {
        return Err("Önizlemeyi inceleyin, geri yüklemek için --yes kullanın.".into());
    }
    if capture(&entries)?.values != before.values {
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
        ["backups"]=>list_backups(),
        ["diff",path]=>restore(Path::new(path),true,false),
        ["restore",path]|["restore",path,"--yes"]=>restore(Path::new(path),false,argv.len()==3),
        _=>Err("profiles list | recommend | preview AD | apply AD --yes | export DOSYA [AD veya --only id1,id2] | preview-import DOSYA | import DOSYA --yes | backup [DOSYA] | backups | diff DOSYA | restore DOSYA --yes".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
