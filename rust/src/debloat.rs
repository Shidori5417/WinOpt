//! Current-user AppX inventory, explicit profile selection and verified removal.
use crate::storage::{local_data, new_log, save_log};
use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::PathBuf, process::Command};

const APPS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "Microsoft.WindowsCamera",
        "Kamera",
        "Medya",
        "Windows Kamera ile fotoğraf ve video çekemezsiniz.",
        "Microsoft.WindowsCamera_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Windows.Photos",
        "Fotoğraflar",
        "Medya",
        "Resimleri açmak ve düzenlemek için başka bir uygulama gerekebilir.",
        "Microsoft.Windows.Photos_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Paint",
        "Paint",
        "Medya",
        "Kaydedilmemiş çizimleri önce kaydedin.",
        "Microsoft.Paint_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.ScreenSketch",
        "Ekran Alıntısı Aracı",
        "Araçlar",
        "Win+Shift+S ve ekran kaydı etkilenebilir.",
        "Microsoft.ScreenSketch_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsCalculator",
        "Hesap Makinesi",
        "Araçlar",
        "Hesap geçmişi ve birim dönüştürücü kaldırılır.",
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsNotepad",
        "Not Defteri",
        "Araçlar",
        "Kaydedilmemiş sekmeler kaybolabilir. Dosyaları önce kaydedin.",
        "Microsoft.WindowsNotepad_8wekyb3d8bbwe",
    ),
    (
        "MicrosoftCorporationII.QuickAssist",
        "Hızlı Yardım",
        "Araçlar",
        "Bu uygulamayla uzaktan yardım alıp veremezsiniz.",
        "MicrosoftCorporationII.QuickAssist_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Copilot",
        "Microsoft Copilot",
        "Üretkenlik",
        "Bağımsız Copilot uygulaması kaldırılır. Diğer uygulamalardaki özellikler kalabilir.",
        "Microsoft.Copilot_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Whiteboard",
        "Microsoft Whiteboard",
        "Üretkenlik",
        "Yerel çizimleri ve panoları önce eşitleyin.",
        "Microsoft.Whiteboard_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Office.OneNote",
        "OneNote for Windows 10",
        "Üretkenlik",
        "Eşitlenmemiş notlar kaybolabilir. Önce yedek alın.",
        "Microsoft.Office.OneNote_8wekyb3d8bbwe",
    ),
    (
        "MSTeams",
        "Microsoft Teams",
        "İletişim",
        "Masaüstü toplantıları ve iş veya okul bildirimleri etkilenir.",
        "MSTeams_8wekyb3d8bbwe",
    ),
    (
        "MicrosoftTeams",
        "Teams (eski kişisel sürüm)",
        "İletişim",
        "Kişisel sohbetlere bu uygulamadan erişemezsiniz.",
        "MicrosoftTeams_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.People",
        "Kişiler",
        "İletişim",
        "Eşitlenmemiş kişileri önce dışarı aktarın.",
        "Microsoft.People_8wekyb3d8bbwe",
    ),
    (
        "microsoft.windowscommunicationsapps",
        "Posta ve Takvim",
        "İletişim",
        "Yerel posta ve takvim verilerini önce dışarı aktarın.",
        "microsoft.windowscommunicationsapps_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.MSPaint",
        "Paint 3D",
        "Medya",
        "Yerel projeler kaybolabilir. Yeniden kurulum mümkün olmayabilir.",
        "Microsoft.MSPaint_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.3DBuilder",
        "3D Builder",
        "Medya",
        "3B modelleri düzenlemek için başka bir araç gerekebilir.",
        "Microsoft.3DBuilder_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.BingNews",
        "Microsoft Haberler",
        "Haber ve içerik",
        "Haber uygulaması ve bildirimleri kaldırılır.",
        "Microsoft.BingNews_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.BingWeather",
        "Hava Durumu",
        "Haber ve içerik",
        "Uygulamadaki konumlar ve tahminler etkilenebilir.",
        "Microsoft.BingWeather_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.MicrosoftSolitaireCollection",
        "Solitaire & Casual Games",
        "Oyun",
        "Eşitlenmemiş oyun ilerlemesi kaybolabilir.",
        "Microsoft.MicrosoftSolitaireCollection_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.GamingApp",
        "Xbox",
        "Oyun",
        "Game Pass kitaplığı ve oyun kurulumları için Xbox uygulaması gerekebilir.",
        "Microsoft.GamingApp_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.XboxGamingOverlay",
        "Xbox Game Bar",
        "Oyun",
        "Win+G, oyun içi araçlar ve ekran kaydı etkilenir.",
        "Microsoft.XboxGamingOverlay_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.XboxApp",
        "Xbox Konsol Yardımcısı",
        "Oyun",
        "Eski Xbox konsol bağlantı özellikleri kaldırılır.",
        "Microsoft.XboxApp_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.YourPhone",
        "Telefon Bağlantısı",
        "İletişim",
        "Telefondan gelen arama, mesaj ve bildirimlere bilgisayardan erişim etkilenir.",
        "Microsoft.YourPhone_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.SkypeApp",
        "Skype",
        "İletişim",
        "Yerel görüşme verileri kaybolabilir.",
        "Microsoft.SkypeApp_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.OutlookForWindows",
        "Yeni Outlook",
        "İletişim",
        "Posta ve takvim erişimi etkilenir. Önce taslaklarınızı eşitleyin.",
        "Microsoft.OutlookForWindows_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.MicrosoftOfficeHub",
        "Microsoft 365 merkezi",
        "Üretkenlik",
        "Microsoft 365 başlangıç uygulaması kaldırılır.",
        "Microsoft.MicrosoftOfficeHub_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.MicrosoftStickyNotes",
        "Yapışkan Notlar",
        "Üretkenlik",
        "Eşitlenmemiş notlar silinebilir. Önce yedekleyin.",
        "Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Todos",
        "Microsoft To Do",
        "Üretkenlik",
        "Eşitlenmemiş görevler kaybolabilir.",
        "Microsoft.Todos_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.PowerAutomateDesktop",
        "Power Automate",
        "Üretkenlik",
        "Masaüstü otomasyonları çalışmayabilir.",
        "Microsoft.PowerAutomateDesktop_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsAlarms",
        "Saat",
        "Araçlar",
        "Alarmlar, zamanlayıcılar ve odak oturumları etkilenir.",
        "Microsoft.WindowsAlarms_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsMaps",
        "Haritalar",
        "Araçlar",
        "Çevrimdışı harita erişimi etkilenebilir.",
        "Microsoft.WindowsMaps_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.GetHelp",
        "Yardım Al",
        "Araçlar",
        "Bazı Windows sorun giderme bağlantıları çalışmayabilir.",
        "Microsoft.GetHelp_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Getstarted",
        "İpuçları",
        "Araçlar",
        "Windows kullanım ipuçları kaldırılır.",
        "Microsoft.Getstarted_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsFeedbackHub",
        "Geri Bildirim Merkezi",
        "Araçlar",
        "Windows geri bildirim ve hata raporlama uygulaması kaldırılır.",
        "Microsoft.WindowsFeedbackHub_8wekyb3d8bbwe",
    ),
    (
        "Clipchamp.Clipchamp",
        "Clipchamp",
        "Medya",
        "Yerel video projelerini ve medya dosyalarını önce yedekleyin.",
        "Clipchamp.Clipchamp_yxz26nhyzhsrt",
    ),
    (
        "Microsoft.ZuneMusic",
        "Medya Oynatıcı",
        "Medya",
        "Ses ve video dosyaları için başka bir oynatıcı gerekebilir.",
        "Microsoft.ZuneMusic_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.ZuneVideo",
        "Filmler ve TV",
        "Medya",
        "Satın alınan içeriklere uygulama üzerinden erişim etkilenir.",
        "Microsoft.ZuneVideo_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.WindowsSoundRecorder",
        "Ses Kaydedici",
        "Medya",
        "Yerel kayıtlarınızı önce yedekleyin.",
        "Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.MixedReality.Portal",
        "Karma Gerçeklik Portalı",
        "Medya",
        "Uyumlu başlıklar için gereken portal kaldırılır.",
        "Microsoft.MixedReality.Portal_8wekyb3d8bbwe",
    ),
    (
        "Microsoft.Microsoft3DViewer",
        "3B Görüntüleyici",
        "Medya",
        "3B dosyaları açmak için başka bir uygulama gerekebilir.",
        "Microsoft.Microsoft3DViewer_8wekyb3d8bbwe",
    ),
];
struct Profile {
    id: &'static str,
    title: &'static str,
    description: &'static str,
    names: &'static [&'static str],
}
const PROFILES: &[Profile] = &[
    Profile {
        id: "light",
        title: "Haber ve öneriler",
        description: "Haberler, hava durumu, ipuçları ve geri bildirim araçları.",
        names: &[
            "Microsoft.BingNews",
            "Microsoft.BingWeather",
            "Microsoft.Getstarted",
            "Microsoft.WindowsFeedbackHub",
        ],
    },
    Profile {
        id: "gaming",
        title: "Oyuncu",
        description: "Xbox ve Game Bar korunur. Haber, öneri ve telefon bağlantısı uygulamaları seçilir.",
        names: &[
            "Microsoft.BingNews",
            "Microsoft.BingWeather",
            "Microsoft.Getstarted",
            "Microsoft.YourPhone",
            "Microsoft.MicrosoftSolitaireCollection",
            "Microsoft.Copilot",
        ],
    },
    Profile {
        id: "office",
        title: "Ofis",
        description: "Oyun uygulamaları seçilir. Xbox kitaplığı ve Game Bar kaydı etkilenebilir.",
        names: &[
            "Microsoft.GamingApp",
            "Microsoft.XboxGamingOverlay",
            "Microsoft.XboxApp",
            "Microsoft.MicrosoftSolitaireCollection",
        ],
    },
    Profile {
        id: "media",
        title: "Alternatif medya oynatıcı",
        description: "Windows oynatıcılarını seçer. Satın alınmış içeriklere erişimi kontrol edin.",
        names: &["Microsoft.ZuneMusic", "Microsoft.ZuneVideo"],
    },
    Profile {
        id: "legacy",
        title: "Eski 3B araçları",
        description: "3B görüntüleme ve karma gerçeklik araçlarını seçer. Yeniden kurulum sınırlı olabilir.",
        names: &[
            "Microsoft.MixedReality.Portal",
            "Microsoft.Microsoft3DViewer",
            "Microsoft.3DBuilder",
        ],
    },
];

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Entry {
    family: String,
    full_name: String,
    version: String,
    removable: bool,
}

const CHECK: &str = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
Import-Module "$PSHOME\Modules\Appx\Appx.psd1" -ErrorAction Stop
function Test-Removable($p) {
    ($p.NonRemovable -eq $false -and $p.IsFramework -eq $false -and
        $p.IsResourcePackage -eq $false -and $p.IsDevelopmentMode -eq $false -and
        $p.IsPartiallyStaged -eq $false -and $p.SignatureKind -eq 'Store' -and $p.Status -eq 'Ok')
}
$packages=@(Appx\Get-AppxPackage -PackageTypeFilter Main)
"#;

const SCAN: &str = r#"
$rows=@(foreach($p in $packages){
    [pscustomobject]@{
        Family=$p.PackageFamilyName
        FullName=$p.PackageFullName
        Version="$($p.Version)"
        Removable=(Test-Removable $p)
    }
})
ConvertTo-Json -InputObject $rows -Compress
"#;
const REMOVE: &str = r#"
$targets=@($packages | Where-Object { $_.PackageFamilyName -eq $env:WINOPT_FAMILY })
if ($targets.Count -ne 1 -or $targets[0].PackageFullName -ne $env:WINOPT_FULLNAME -or
    !(Test-Removable $targets[0])) { throw 'Paket değişti veya korumalı.' }
Appx\Remove-AppxPackage -Package $targets[0].PackageFullName -ErrorAction Stop
"#;

fn appx(target: Option<&Entry>) -> Result<String, String> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buf = [0u16; 260];
    // SAFETY: the buffer holds exactly the advertised number of UTF-16 units.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("Sistem klasörü bulunamadı.".into());
    }
    let exe = PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    let mut command = Command::new(exe);
    let action = if let Some(p) = target {
        command
            .env("WINOPT_FAMILY", &p.family)
            .env("WINOPT_FULLNAME", &p.full_name);
        REMOVE
    } else {
        SCAN
    };
    let out = command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("{CHECK}\n{action}"),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn scan() -> Result<Vec<Entry>, String> {
    serde_json::from_str(appx(None)?.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Paket listesi okunamadı. {e}"))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
struct Record {
    id: String,
    time: String,
    title: String,
    family: String,
    version: String,
    profile: String,
    status: String,
    error: Option<String>,
}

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

fn history() -> Result<(), String> {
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
    let result = appx(Some(entry)).and_then(|_| scan()).and_then(|entries| {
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

pub fn run(args: &[String]) -> Result<(), String> {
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
        [cmd] if cmd=="--history"=>return history(),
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
    if let Some(p) = profile {
        println!("{} • {} eşleşme", p.title, rows.len());
    }
    rows.sort();
    if !apply {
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
    if apply {
        for entry in targets {
            remove(entry, profile.map_or("Elle seçim", |p| p.title))?;
            println!("Kaldırıldı • {}", entry.family);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
