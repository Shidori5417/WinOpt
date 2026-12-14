//! Current-user AppX inventory, explicit profile selection and verified removal.
use crate::debloat_report::*;
use crate::storage::{local_data, new_log, save_log};
use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs};

#[derive(Deserialize, Serialize, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Entry {
    pub(crate) family: String,
    pub(crate) full_name: String,
    pub(crate) version: String,
    pub(crate) removable: bool,
}

#[path = "packages.rs"]
mod packages;
pub(crate) use packages::{Labels, scan, scan_labels};

fn record(s: &str) -> Option<(DateTime<FixedOffset>, Record)> {
    let r: Record = serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()?;
    let id = r.id.replace('-', "");
    let time = DateTime::parse_from_rfc3339(&r.time).ok()?;
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || id.bytes().all(|b| b == b'0')
        || time.timestamp() <= -62135596800
        || r.family.trim().is_empty()
        || r.title.trim().is_empty()
    {
        return None;
    }
    Some((time, r))
}

fn history(json: bool) -> Result<(), String> {
    let dir = local_data()?.join(r"WinOpt\DebloatHistory");
    let mut rows = Vec::new();
    let mut skipped = 0;
    if dir.exists() {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            {
                continue;
            }
            if entry
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 1024 * 1024)
                && let Some(row) = fs::read_to_string(path).ok().and_then(|s| record(&s))
            {
                rows.push(row);
            } else {
                skipped += 1;
            }
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.0));
    if json {
        return report(&History {
            records: rows.into_iter().map(|(_, r)| r).collect(),
            skipped,
        });
    }
    let count = rows.len();
    for (time, r) in rows {
        println!(
            "{} • {} • {} • {} • {} • {}",
            r.title,
            time.with_timezone(&Local).format("%d.%m.%Y %H:%M"),
            r.profile,
            r.version,
            r.status,
            r.family
        );
        if let Some(msg) = r.error {
            println!("  {msg}");
        }
    }
    println!("{count} işlem • {skipped} okunamayan kayıt");
    Ok(())
}

fn match_family<'a>(entries: &'a [Entry], family: &str) -> (Option<&'a Entry>, bool) {
    let mut matches = entries
        .iter()
        .filter(|e| e.family.eq_ignore_ascii_case(family));
    let first = matches.next();
    (
        first,
        first.is_some_and(|e| e.removable) && matches.next().is_none(),
    )
}

pub(crate) fn remove_installed(entry: &Entry) -> Result<(), String> {
    let name = entry.family.split('_').next().unwrap_or_default();
    if crate::apps::protected_store(name)
        || name.is_empty()
        || !entry.removable
        || entry.full_name.is_empty()
    {
        return Err("Uygulama korumalı.".into());
    }
    packages::remove(entry)
}

fn remove(entry: &Entry, profile: &str) -> Result<(), String> {
    let app = APPS
        .iter()
        .find(|a| a.4.eq_ignore_ascii_case(&entry.family))
        .ok_or("Bu paket kaldırma listesinde değil.")?;
    if !entry.removable || entry.full_name.is_empty() {
        return Err("Uygulama korumalı.".into());
    }
    let (mut file, id) = new_log("DebloatHistory")?;
    let mut r = Record {
        id,
        time: Local::now().to_rfc3339(),
        title: app.1.into(),
        family: entry.family.clone(),
        version: entry.version.clone(),
        profile: profile.into(),
        status: "Doğrulanmadı".into(),
        error: None,
    };
    save_log(&mut file, &r)?;
    let result = packages::remove(entry)
        .and_then(|_| scan())
        .and_then(|entries| {
            if match_family(&entries, &entry.family).0.is_some() {
                Err("Kaldırma doğrulanamadı. Paket hâlâ kurulu.".into())
            } else {
                Ok(())
            }
        });
    match &result {
        Ok(()) => r.status = "Kaldırıldı".into(),
        Err(e) => r.error = Some(e.clone()),
    }
    save_log(&mut file, &r)?;
    result
}

fn removal_digest(selection: &[String], targets: &[&Entry]) -> Result<String, String> {
    let plan = serde_json::to_vec(&("debloat", selection, targets)).map_err(|e| e.to_string())?;
    Ok(format!("{:X}", Sha256::digest(plan)))
}

fn report(value: &impl Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string(value).map_err(|e| e.to_string())?
    );
    Ok(())
}
fn process_queue(
    targets: &[&Entry],
    controlled: bool,
    stop: &std::sync::atomic::AtomicBool,
    mut perform: impl FnMut(&Entry) -> Result<(), String>,
) -> Result<(), String> {
    let total = targets.len();
    let mut completed = 0;
    let mut errors = Vec::new();
    for (i, entry) in targets.iter().copied().enumerate() {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }
        if controlled {
            eprintln!("WINOPT_STEP {i} {total}");
        }
        match perform(entry) {
            Ok(()) => {
                completed += 1;
                if !controlled {
                    println!("Kaldırıldı • {}", entry.family);
                }
            }
            Err(e) if controlled => errors.push(format!("{} • {e}", entry.family)),
            Err(e) => return Err(e),
        }
    }
    let skipped = total - completed - errors.len();
    println!(
        "{completed} kaldırıldı • {} hata • {skipped} atlandı",
        errors.len()
    );
    if errors.is_empty() && skipped == 0 {
        Ok(())
    } else {
        Err(if errors.is_empty() {
            "Kuyruk durduruldu.".into()
        } else {
            errors.join("\n")
        })
    }
}
pub fn run(args: &[String]) -> Result<(), String> {
    let (args, snapshot) = match args {
        [selection @ .., flag, key]
            if flag == "--snapshot"
                && matches!(selection.len(), 4 | 6)
                && selection[2] == "--remove" =>
        {
            (selection, Some(key.as_str()))
        }
        _ => (args, None),
    };
    let (args, source) = match args {
        [cmd, _, op, mode, flag, id]
            if cmd == "--only"
                && op == "--remove"
                && matches!(mode.as_str(), "--dry-run" | "--yes")
                && flag == "--source" =>
        {
            (
                &args[..4],
                Some(
                    PROFILES
                        .iter()
                        .find(|p| p.id == id)
                        .ok_or("Geçersiz profil.")?,
                ),
            )
        }
        _ => (args, None),
    };
    let (args, apply, removal) = match args {
        [cmd, _, op, mode]
            if matches!(cmd.as_str(), "--profile" | "--only")
                && op == "--remove"
                && matches!(mode.as_str(), "--yes" | "--dry-run") =>
        {
            (&args[..2], mode == "--yes", true)
        }
        _ => (args, false, false),
    };
    let mut only = BTreeSet::new();
    let mut profile = None;
    match args {
        [cmd] if cmd=="--profiles"=>{
            for p in PROFILES {println!("{} • {} • {}",p.id,p.title,p.description);}
            return Ok(());
        }
        [cmd] if cmd=="--history"=>return history(false),
        [cmd,json] if cmd=="--history" && json=="--json"=>return history(true),
        [cmd] if cmd=="--json"=>{
            let entries=scan()?;
            return report(&APPS.iter().filter_map(|&(name,_,_,_,family)|{
                let (entry,removable)=match_family(&entries,family);
                entry.map(|e|Package{name:name.into(),version:e.version.clone(),removable})
            }).collect::<Vec<_>>());
        }
        [cmd,id] if cmd=="--profile"=>profile=Some(PROFILES.iter().find(|p|p.id.eq_ignore_ascii_case(id)).ok_or("Profil bulunamadı. winopt debloat --profiles ile listeleyin.")?),
        [cmd,names] if cmd=="--only"=>{
            only.extend(names.split(',').map(|s|s.trim().to_ascii_lowercase()));
            if only.iter().any(|s| !APPS.iter().any(|a|a.0.eq_ignore_ascii_case(s))) {return Err("Listede olmayan paket adı. Önce winopt debloat ile tarayın.".into());}
        }
        []=>(),
        _=>return Err("debloat [--profiles | --history | (--profile AD | --only PAKET,...) [--remove (--dry-run | --yes)]]".into())
    }
    let entries = scan()?;
    let mut count = 0;
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    for &(name, title, group, effect, family) in APPS {
        let (entry, removable) = match_family(&entries, family);
        count += usize::from(removable);
        let selected = match profile {
            Some(p) => removable && p.names.contains(&name),
            None if only.is_empty() => entry.is_some(),
            None => only.contains(&name.to_ascii_lowercase()),
        };
        if selected {
            if removal {
                if !removable {
                    return Err(format!(
                        "{name} kurulu değil veya korumalı. Listeyi yenileyin."
                    ));
                }
                targets.push(entry.ok_or("Paket bulunamadı.")?);
            }
            let status = match entry {
                None => "Kurulu değil".to_owned(),
                Some(e) if removable => format!("Kurulu • {}", e.version),
                _ => "Korumalı veya kullanılamıyor".to_owned(),
            };
            rows.push((!removable, group, title, name, status, effect));
        }
    }
    if let Some(expected) = snapshot {
        let mut selection = args.to_vec();
        if let Some(p) = source {
            selection.push(p.id.into());
        }
        let digest = removal_digest(&selection, &targets)?;
        if expected == "new" && !apply {
            println!("Önizleme özeti • {digest}");
        } else if !digest.eq_ignore_ascii_case(expected) {
            return Err("Paket seçimi veya sürümü değişti. Yeniden önizleyin.".into());
        }
    }
    if let Some(p) = profile {
        println!("{} • {} eşleşme", p.title, rows.len());
    }
    rows.sort();
    if apply {
        let controlled = std::env::var_os("WINOPT_QUEUE_PIPE").is_some();
        let stop = crate::apps::queue_stop(controlled);
        let title = profile.or(source).map_or("Elle seçim", |p| p.title);
        return process_queue(&targets, controlled, &stop, |entry| remove(entry, title));
    } else {
        println!("Salt okunur önizleme");
    }
    if removal {
        println!(
            "Yalnızca mevcut hesaptan kaldırılır. Yerel uygulama verileri silinebilir. Bu işlem geri alınamaz."
        );
    }
    for (_, _, title, name, status, effect) in rows {
        println!("{title} • {name} • {status}\n  {effect}");
    }
    println!("{} tanımlı uygulama • {count} kaldırılabilir.", APPS.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removal_binds_package_set_and_version() {
        let selection = ["--profile".into(), "light".into()];
        let mut app = Entry {
            family: "A".into(),
            full_name: "A_1".into(),
            version: "1".into(),
            removable: true,
        };
        let digest = removal_digest(&selection, &[&app]).unwrap();
        assert_ne!(digest, removal_digest(&selection, &[]).unwrap());
        app.version = "2".into();
        assert_ne!(digest, removal_digest(&selection, &[&app]).unwrap());
    }
    #[test]
    fn stop_only_skips_remaining_packages() {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let item = Entry {
            family: "a".into(),
            full_name: "a_1".into(),
            version: "1".into(),
            removable: true,
        };
        let mut count = 0;
        let result = process_queue(&[&item, &item], true, &stop, |_| {
            count += 1;
            stop.store(true, std::sync::atomic::Ordering::Release);
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(count, 1);
    }
    #[test]
    fn profile_members_exist() {
        assert_eq!(APPS.len(), 40);
        for p in PROFILES {
            for name in p.names {
                assert!(APPS.iter().any(|a| a.0 == *name));
            }
        }
    }
    #[test]
    fn duplicate_families_are_protected() {
        let entries:Vec<Entry>=serde_json::from_str(r#"[{"Family":"a","FullName":"x","Version":"1","Removable":true},{"Family":"A","FullName":"y","Version":"2","Removable":true}]"#).unwrap();
        assert!(!match_family(&entries, "A").1);
        assert!(match_family(&entries[..1], "A").1);
        assert!(!match_family(&entries, "B").1);
    }
    #[test]
    fn unsafe_selections_are_rejected_before_query() {
        for args in [
            vec!["--remove", "--yes"],
            vec!["--only", "", "--remove", "--yes"],
            vec!["--profile", "unknown", "--remove", "--yes"],
            vec!["--profile", "light", "--remove"],
            vec!["--profile", "light", "--remove", "--yes", "--dry-run"],
        ] {
            assert!(run(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
    }
}
