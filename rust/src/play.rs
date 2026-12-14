//! Only profile keys are persisted. A watcher never launches an executable from a profile.
use crate::engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
};
type Result<T> = std::result::Result<T, String>;
fn err(e: impl ToString) -> String {
    e.to_string()
}
pub(crate) fn root() -> Result<PathBuf> {
    Ok(PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Kullanıcı klasörü yok.")?).join("WinOpt"))
}
pub(crate) fn lock(name: &str) -> Result<File> {
    let dir = root()?;
    fs::create_dir_all(&dir).map_err(err)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))
        .map_err(err)?;
    lock.try_lock()
        .map_err(|e| format!("Kilit alınamadı: {e}"))?;
    Ok(lock)
}
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp).map_err(err)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    result
        .and_then(|_| fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
        .map_err(err)
}
pub(crate) struct Target(OwnedHandle);
impl Target {
    pub(crate) fn get(pid: u32) -> Result<Self> {
        // SAFETY: OpenProcess transfers a new handle or returns NULL.
        unsafe {
            let h = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if h.is_null() {
                return Err("İşlem bulunamadı veya erişilemiyor.".into());
            }
            Ok(Self(OwnedHandle::from_raw_handle(h)))
        }
    }
    pub(crate) fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
    pub(crate) fn started(&self) -> Result<u64> {
        use windows_sys::Win32::{Foundation::FILETIME, System::Threading::GetProcessTimes};
        let [mut start, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: the owned process handle stays live and the four outputs are distinct.
        if unsafe {
            GetProcessTimes(
                self.0.as_raw_handle(),
                &mut start,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err("İşlem başlangıç zamanı okunamadı.".into());
        }
        Ok((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
    }
    pub(crate) fn path(&self) -> Option<String> {
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        // SAFETY: size is in UTF-16 code units. The handle remains live across the query.
        if unsafe {
            QueryFullProcessImageNameW(self.0.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len)
        } == 0
        {
            return None;
        }
        String::from_utf16(&buf[..len as usize]).ok()
    }
}
pub(crate) fn processes() -> Result<Vec<(u32, String)>> {
    let mut items = vec![];
    // SAFETY: snapshot is closed by OwnedHandle. dwSize is required by both entry points.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(err(std::io::Error::last_os_error()));
        }
        let handle = OwnedHandle::from_raw_handle(h);
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        if Process32FirstW(handle.as_raw_handle(), &mut row) == 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        loop {
            let len = row
                .szExeFile
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(row.szExeFile.len());
            items.push((
                row.th32ProcessID,
                String::from_utf16_lossy(&row.szExeFile[..len]),
            ));
            if Process32NextW(handle.as_raw_handle(), &mut row) == 0 {
                break;
            }
        }
    }
    Ok(items)
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Entry {
    pub(super) executable: String,
    pub(super) title: String,
    pub(super) profile: String,
}
fn preset(key: &str) -> Result<&'static str> {
    match key {
        "gaming" => Ok("oyun"),
        "competitive" => Ok("rekabetci"),
        _ => Err("Profil gaming veya competitive olmalı.".into()),
    }
}
fn validate(row: &Entry) -> Result<()> {
    preset(&row.profile)?;
    let p = Path::new(&row.executable);
    if !p.is_absolute()
        || !matches!(p.components().next(),Some(std::path::Component::Prefix(s)) if matches!(s.kind(),std::path::Prefix::Disk(_)))
        || !p.components().skip(2).all(super::plain)
        || !p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        || row.title.trim().is_empty()
        || row.title.encode_utf16().count() > 256
        || row.title.chars().any(char::is_control)
    {
        return Err("Geçersiz oyun profili veya dosya yolu.".into());
    }
    Ok(())
}
pub(super) fn checked(input: &str) -> Result<String> {
    let path = Path::new(input);
    let p = path
        .parent()
        .and_then(super::directory)
        .and_then(|dir| super::executable(&dir, Path::new(path.file_name()?)))
        .ok_or("Yerel bir oyun .exe dosyası seçin.")?;
    if ["winopt.exe", "winopt-cli.exe"]
        .iter()
        .any(|n| p.file_name().is_some_and(|s| s.eq_ignore_ascii_case(n)))
    {
        return Err("WinOpt yerine oyunu seçin.".into());
    }
    Ok(p.display().to_string())
}
pub(super) fn entries() -> Result<Vec<Entry>> {
    let path = root()?.join("game-profiles.json");
    if !path.try_exists().map_err(err)? {
        return Ok(vec![]);
    }
    let mut raw = String::new();
    File::open(path)
        .map_err(err)?
        .take(super::LIMIT + 1)
        .read_to_string(&mut raw)
        .map_err(err)?;
    if raw.len() as u64 > super::LIMIT {
        return Err("Profil dosyası çok büyük.".into());
    }
    let list: Vec<Entry> = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(err)?;
    for e in &list {
        validate(e)?
    }
    Ok(list)
}
fn update(path: &str, profile: Option<&str>, title: Option<&str>) -> Result<()> {
    let _guard = lock("game-profiles.lock")?;
    let mut rows = entries()?;
    let path = if profile.is_some() {
        checked(path)?
    } else {
        path.to_owned()
    };
    let key = path.to_lowercase();
    let mut old_title = None;
    rows.retain(|e| {
        if e.executable.to_lowercase() == key {
            old_title = Some(e.title.clone());
            false
        } else {
            true
        }
    });
    if let Some(profile) = profile {
        let title = title
            .or(old_title.as_deref())
            .or_else(|| Path::new(&path).file_stem()?.to_str())
            .ok_or("Geçersiz ad.")?
            .trim()
            .to_string();
        let e = Entry {
            executable: path,
            title,
            profile: profile.into(),
        };
        validate(&e)?;
        rows.push(e);
    } else if old_title.is_none() {
        return Err("Kayıt bulunamadı.".into());
    }
    let data = serde_json::to_vec(&rows).map_err(err)?;
    if data.len() as u64 > super::LIMIT {
        return Err("Profil dosyası çok büyük.".into());
    }
    replace(&root()?.join("game-profiles.json"), &data)?;
    println!("Oyun profilleri güncellendi.");
    Ok(())
}
fn selected(path: &str) -> Result<Entry> {
    let key = checked(path)?.to_lowercase();
    entries()?
        .into_iter()
        .find(|r| r.executable.to_lowercase() == key)
        .ok_or("Önce oyuna bir profil kaydedin.".into())
}
fn status(message: &str) -> Result<()> {
    replace(&root()?.join("game-watch.txt"), message.as_bytes())
}
fn watch(row: Entry) -> Result<()> {
    let ids = crate::profiles::preset_ids(preset(&row.profile)?)?;
    let path = row.executable.to_lowercase();
    let filename = Path::new(&path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Oyun adı bulunamadı.")?;
    let stop = root()?.join("game-watch.stop");
    if stop.try_exists().map_err(err)? {
        fs::remove_file(&stop).map_err(err)?
    }
    status(&format!("{} • {} bekleniyor", row.title, row.profile))?;
    let target = loop {
        if stop.try_exists().map_err(err)? {
            return Ok(());
        }
        if let Some(game) = processes()?
            .into_iter()
            .filter(|(_, name)| name.to_lowercase() == filename)
            .filter_map(|(pid, _)| Target::get(pid).ok())
            .find(|p| p.path().is_some_and(|s| s.to_lowercase() == path) && p.running())
        {
            break game;
        }
        thread::sleep(Duration::from_secs(2));
    };
    let session = root()?.join("game-sessions");
    fs::create_dir_all(&session).map_err(err)?;
    if pending()?.is_some() {
        return Err("Önceki oturum yarım kalmış. games --recover --yes ile geri alın.".into());
    }
    let dir = session.display().to_string();
    status(&format!(
        "{} • {} • İzleniyor\nGeri alma klasörü: {dir}",
        row.title, row.profile
    ))?;
    if !target.running() || stop.try_exists().map_err(err)? {
        return Ok(());
    }
    // Always inspect the isolated journal, including after a partial apply failure.
    let applied = engine::run(
        "apply",
        &[
            "--only".into(),
            ids.join(","),
            "--yes".into(),
            "--no-restore-point".into(),
            "--journal-dir".into(),
            dir.clone(),
        ],
    );
    while applied.is_ok() && target.running() && matches!(stop.try_exists(), Ok(false)) {
        thread::sleep(Duration::from_millis(500))
    }
    recover().map_err(|e| format!("{e}\nGeri alma klasörü: {dir}"))?;
    applied
}
fn pending() -> Result<Option<PathBuf>> {
    let dir = root()?.join("game-sessions");
    if !dir.try_exists().map_err(err)? {
        return Ok(None);
    }
    if super::directory(&dir).is_none() {
        return Err("Güvenli bir oturum klasörü bulunamadı.".into());
    }
    let mut found = None;
    for f in fs::read_dir(&dir).map_err(err)? {
        let f = f.map_err(err)?;
        if f.file_type().map_err(err)?.is_file()
            && f.path().extension().is_some_and(|v| v == "json")
            && found.replace(f.path()).is_some()
        {
            return Err(format!(
                "Birden fazla oturum kaydı var. Kayıtları ayrı ayrı inceleyin: {}",
                dir.display()
            ));
        }
    }
    Ok(found)
}
fn recover() -> Result<()> {
    let Some(file) = pending()? else {
        return Ok(());
    };
    let ids = crate::profiles::preset_ids("rekabetci")?;
    let choices = crate::catalog::load_for_apply(&["--only".into(), ids.join(",")])?;
    let journal: Value =
        serde_json::from_reader(File::open(&file).map_err(err)?.take(super::LIMIT)).map_err(err)?;
    for entry in journal["entries"]
        .as_array()
        .ok_or("Geçersiz oturum kaydı.")?
    {
        if !choices.iter().any(|t| {
            t["id"] == entry["tweakId"]
                && t["actions"]
                    .as_array()
                    .is_some_and(|a| a.contains(&entry["action"]))
        }) {
            return Err("Kayıt oyun profiliyle uyuşmuyor.".into());
        }
    }
    engine::run(
        "revert",
        &[
            "--journal".into(),
            file.display().to_string(),
            "--yes".into(),
        ],
    )
}
fn temporary(path: &str, profile: &str) -> Result<Entry> {
    let executable = checked(path)?;
    let title = Path::new(&executable)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Oyun adı okunamadı.")?
        .to_owned();
    let row = Entry {
        executable,
        title,
        profile: profile.into(),
    };
    validate(&row)?;
    Ok(row)
}

// Even with Stdio::null(), Windows can inherit extra copies of the CLI
// pipes. Keeping a writer open prevents the desktop from ever seeing EOF.
fn isolate_watch_pipes() -> Result<()> {
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation},
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
    };
    let input = std::io::stdin();
    let output = std::io::stdout();
    let errors = std::io::stderr();
    for handle in [
        input.as_raw_handle(),
        output.as_raw_handle(),
        errors.as_raw_handle(),
    ] {
        // SAFETY: only change the inheritance bit of the current process's
        // borrowed pipe handles. This one-shot CLI exits after starting the watcher.
        unsafe {
            if !handle.is_null()
                && handle != INVALID_HANDLE_VALUE
                && GetFileType(handle) == FILE_TYPE_PIPE
                && SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
    }
    Ok(())
}

fn start(path: &str, once: Option<&str>) -> Result<()> {
    let row = match once {
        Some(key) => temporary(path, key)?,
        None => selected(path)?,
    };
    let guard = lock("game-watch.lock")?;
    if pending()?.is_some() {
        return Err("Önceki oturum yarım kalmış. games --recover --yes ile geri alın.".into());
    }
    isolate_watch_pipes()?;
    status("İzleme başlatılıyor…")?;
    drop(guard);
    let mut worker = Command::new(env::current_exe().map_err(err)?)
        .args([
            "games",
            if once.is_some() {
                "--watch-once-worker"
            } else {
                "--watch-worker"
            },
            &row.executable,
            &row.profile,
            "--yes",
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    for _ in 0..60 {
        thread::sleep(Duration::from_millis(50));
        if worker
            .try_wait()
            .map_err(err)?
            .is_some_and(|s| !s.success())
        {
            return Err("İzleme başlatılamadı. games --status ile kontrol edin.".into());
        }
        if let Ok(state) = fs::read_to_string(root()?.join("game-watch.txt"))
            && !state.starts_with("İzleme başlatılıyor")
        {
            println!("{state}\nOyunu kendiniz açın. İlk oturum bitince ayarlar geri alınır.");
            return Ok(());
        }
    }
    Err("İzleme durumunu games --status ile kontrol edin.".into())
}
pub(super) fn run(args: &[String]) -> Result<()> {
    match args{
        [f] if f=="--profiles"=>{
            let mut rows=entries()?;
            rows.sort_by_key(|e|e.title.to_lowercase());
            println!("{} kayıtlı oyun",rows.len());
            for row in rows{println!("{} • {}\n  {}",row.title,row.profile,row.executable)}
        },
        [f,path,key,yes] if f=="--save"&&yes=="--yes"=>return update(path,Some(key),None),
        [f,path,key,title,yes] if f=="--save"&&yes=="--yes"=>return update(path,Some(key),Some(title)),
        [f,path,yes] if f=="--forget"&&yes=="--yes"=>return update(path,None,None),
        [f,path,yes] if f=="--watch"&&yes=="--yes"=>return start(path,None),
        [f,path,key,yes] if f=="--watch-once"&&yes=="--yes"=>return start(path,Some(key)),
        [f,path,key,yes] if matches!(f.as_str(),"--watch-worker"|"--watch-once-worker")&&yes=="--yes"=>{
            let _guard=lock("game-watch.lock")?;
            let entry=if f=="--watch-once-worker"{temporary(path,key)}else{selected(path)};
            let result=entry.and_then(|row|if row.profile==*key{watch(row)}else{Err("Profil değişti.".into())});
            status(&match &result{Ok(_)=>"İzleme sona erdi.".into(),Err(e)=>format!("İzleme hatası: {e}")})?;
            return result
        }
        [f] if f=="--status"=>{
            let p=root()?.join("game-watch.txt");
            if !p.try_exists().map_err(err)?{println!("İzleme kapalı.")}else{
                if lock("game-watch.lock").is_ok(){println!("İzleme kapalı. Son durum:")}
                let mut s=String::new();File::open(p).map_err(err)?.take(16384).read_to_string(&mut s).map_err(err)?;println!("{s}")
            }
        },
        [f,yes] if f=="--recover"&&yes=="--yes"=>{
            let _guard=lock("game-watch.lock")?;
            if pending()?.is_none(){return Err("Bekleyen oturum kaydı yok.".into())}
            recover()?;
            status("Oturum geri alındı.")?;
        },
        [f,yes] if f=="--stop"&&yes=="--yes"=>{
            if lock("game-watch.lock").is_ok(){return Err("İzleme kapalı.".into())}
            let p=root()?.join("game-watch.stop");
            if !p.try_exists().map_err(err)?{File::create_new(p).map_err(err)?;}
            println!("Durdurma istendi. Geri alma sonucunu games --status ile kontrol edin.")
        },
        [f] if f=="--check"=>return check(),
        [f] if f=="--load"=>return load(),
        _=>return Err("games [--gpu EXE 0|1|2 --dry-run|--yes] | --profiles | --save EXE gaming|competitive [AD] --yes | --forget EXE --yes | --watch EXE --yes | --stop --yes | --status | --load | --check".into())
    }
    Ok(())
}

pub(crate) fn check() -> Result<()> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    };
    let gpus = crate::wmi::query(
        "Win32_VideoController",
        &[
            "Name",
            "DriverVersion",
            "CurrentRefreshRate",
            "CurrentHorizontalResolution",
            "CurrentVerticalResolution",
        ],
    )?;
    for gpu in &gpus {
        let name = gpu["Name"].as_str().unwrap_or("GPU");
        println!(
            "{name} • {}",
            gpu["DriverVersion"].as_str().unwrap_or("Bilinmiyor")
        );
        if let Some(hz) = gpu["CurrentRefreshRate"].as_u64().filter(|v| *v > 1) {
            println!(
                "{} × {} • {hz} Hz • {:.2} ms / yenileme",
                gpu["CurrentHorizontalResolution"],
                gpu["CurrentVerticalResolution"],
                1000. / hz as f64
            )
        }
        if name.to_lowercase().contains("arc") {
            println!(
                "{}",
                crate::system::intel::read(false)
                    .unwrap_or_else(|| "Resizable BAR • Veri yok".into())
            )
        }
    }
    println!("\nKayıt tercihleri • Donanım desteğini ayrıca doğrulayın.");
    let show = |name: &str, current: Option<u32>, on: u32| {
        let state = match current {
            Some(v) if v == on => "Açık",
            Some(v) if v == on - 1 => "Kapalı",
            _ => "Varsayılan veya bilinmiyor",
        };
        println!("{name} • {state}")
    };
    for (name, key, path, field, on) in [
        (
            "Oyun Modu",
            HKEY_CURRENT_USER,
            r"Software\Microsoft\GameBar",
            "AutoGameModeEnabled",
            1,
        ),
        (
            "Arka plan kaydı",
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
            "HistoricalCaptureEnabled",
            1,
        ),
        (
            "HAGS",
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
            "HwSchMode",
            2,
        ),
    ] {
        show(
            name,
            RegKey::predef(key)
                .open_subkey(path)
                .and_then(|k| k.get_value(field))
                .ok(),
            on,
        )
    }
    let settings: String = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(super::GPU_KEY)
        .and_then(|k| k.get_value("DirectXUserGlobalSettings"))
        .unwrap_or_default();
    for (field, name) in [
        ("SwapEffectUpgradeEnable", "Pencereli oyunlar"),
        ("VRROptimizeEnable", "Değişken yenileme"),
    ] {
        show(
            name,
            settings
                .split(';')
                .filter_map(|v| v.split_once('='))
                .find(|(k, _)| k.eq_ignore_ascii_case(field))
                .and_then(|(_, v)| v.parse().ok()),
            1,
        )
    }
    println!(
        "\nÇalışan oyun ve kayıt araçları • İşlem varlığı kaplamanın etkin olduğunu göstermez."
    );
    let items = processes()?;
    for name in [
        "GameBar",
        "Discord",
        "obs64",
        "GameOverlayUI",
        "RTSS",
        "steam",
        "EpicGamesLauncher",
        "XboxPcApp",
    ] {
        let exe = format!("{name}.exe");
        if items.iter().any(|(_, s)| s.eq_ignore_ascii_case(&exe)) {
            println!("• {name}")
        }
    }
    Ok(())
}
type Sample = (f64, Option<f64>, f64);
fn describe(samples: &[Sample]) -> Result<String> {
    if samples.is_empty() {
        return Err("Ölçüm alınamadı.".into());
    }
    let gpu: Vec<_> = samples
        .iter()
        .filter_map(|s| s.1.filter(|g| (0.0..=100.0).contains(g)))
        .collect();
    let n = samples.len();
    let gpu_text = if gpu.is_empty() {
        "Veri yok".into()
    } else {
        format!(
            "%{:.1} ({}/{n} örnek)",
            gpu.iter().sum::<f64>() / gpu.len() as f64,
            gpu.len()
        )
    };
    let high = |count| count * 5 >= 4 * n;
    let cpu_high = high(samples.iter().filter(|s| s.0 >= 90.).count());
    let gpu_high = high(gpu.iter().filter(|&&v| v >= 95.).count());
    let ram_high = high(samples.iter().filter(|s| s.2 >= 90.).count());
    let finding = match (cpu_high, gpu_high) {
        (true, true) => {
            "İşlemci ve grafik motoru birlikte yüksek yükte. Daha düşük çözünürlükte aynı sahneyi karşılaştırın."
        }
        (false, true) => {
            "Grafik motoru sürekli yüksek yükte. Çözünürlüğü azaltıp kare sürelerini karşılaştırın."
        }
        (true, false) => "Toplam işlemci yükü yüksek. Arka plan süreçlerini inceleyin.",
        _ => {
            "Sürekli yüksek toplam yük görülmedi. FPS sınırı veya tek çekirdek yükü etkili olabilir."
        }
    };
    let ram = if ram_high {
        "\nBellek kullanımı yüksek. En çok bellek kullanan süreçleri inceleyin."
    } else {
        ""
    };
    Ok(format!(
        "Sistem ortalamaları • CPU %{:.1} • En yoğun GPU motoru {gpu_text} • RAM %{:.1}\n{finding}{ram}\nBu değerler tüm sistemi kapsar. Tek başına oyun darboğazını kanıtlamaz.",
        samples.iter().map(|s| s.0).sum::<f64>() / n as f64,
        samples.iter().map(|s| s.2).sum::<f64>() / n as f64
    ))
}
pub(crate) fn load() -> Result<()> {
    let mut samples = vec![];
    for _ in 0..5 {
        let gpu = thread::spawn(crate::sensor_sources::usage);
        let (cpu, used, total) = crate::system::sample(3)?;
        samples.push((cpu, gpu.join().unwrap_or(None), 100. * used / total));
    }
    println!("{}", describe(&samples)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn process_snapshot_and_handle_agree_on_own_image() {
        let pid = std::process::id();
        let target = Target::get(pid).unwrap();
        assert!(target.running());
        let path = target.path().unwrap();
        let name = Path::new(&path).file_name().unwrap().to_string_lossy();
        assert!(
            processes()
                .unwrap()
                .iter()
                .any(|(id, title)| *id == pid && title.eq_ignore_ascii_case(&name))
        );
    }
    #[test]
    fn load_requires_four_high_samples_even_with_missing_gpu() {
        let mut data = vec![(90., Some(95.), 90.); 5];
        data[0] = (0., None, 0.);
        let text = describe(&data).unwrap();
        assert!(text.contains("birlikte") && text.contains("Bellek kullanımı"));
        data[1].1 = None;
        assert!(describe(&data).unwrap().contains("Toplam işlemci"));
        assert!(describe(&[]).is_err());
    }
    #[test]
    fn csharp_preferences_are_data_only() {
        let mut row: Entry = serde_json::from_value(
            json!({"Executable":r"C:\Games\demo.exe","Title":"Demo","Profile":"gaming"}),
        )
        .unwrap();
        validate(&row).unwrap();
        assert_eq!(serde_json::to_value(&row).unwrap()["Profile"], "gaming");
        row.profile = "powershell".into();
        assert!(validate(&row).is_err());
        row.profile = "competitive".into();
        for path in [
            r"\\server\game.exe",
            r"C:\demo.exe:other.exe",
            r"C:\..\demo.exe",
            "game.exe",
        ] {
            row.executable = path.into();
            assert!(validate(&row).is_err());
        }
    }
}
