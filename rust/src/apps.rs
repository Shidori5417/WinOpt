//! Curated package selection, WinGet inventory, installation queue and verification.
use crate::{
    app_report::{App, Catalog, Preset, Report},
    upgrade_report::Upgrade,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    env,
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
};

#[path = "app_history.rs"]
mod app_history;
#[path = "installed.rs"]
mod installed;
#[path = "portable.rs"]
mod portable;
pub(crate) use installed::protected_store;
type Result<T> = std::result::Result<T, String>;
pub const CANCELLED: &str = "Uygulama kuyruğu iptal edildi.";
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::System::Console::{CTRL_C_EVENT, SetConsoleCtrlHandler};

// One queue per CLI process. The Windows callback cannot borrow stack data,
// log to the console or wait for WinGet. A second Ctrl+C keeps its OS default.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn interrupt(event: u32) -> i32 {
    first_interrupt(event, &INTERRUPTED)
}
fn first_interrupt(event: u32, flag: &AtomicBool) -> i32 {
    (event == CTRL_C_EVENT && !flag.swap(true, Ordering::AcqRel)) as i32
}
#[test]
fn only_first_console_interrupt_is_consumed() {
    let flag = AtomicBool::new(false);
    assert_eq!(
        first_interrupt(windows_sys::Win32::System::Console::CTRL_CLOSE_EVENT, &flag),
        0
    );
    assert!(!stopping(&flag));
    assert_eq!(first_interrupt(CTRL_C_EVENT, &flag), 1);
    assert!(stopping(&flag));
    assert_eq!(first_interrupt(CTRL_C_EVENT, &flag), 0);
}
struct InterruptGuard(bool);
impl InterruptGuard {
    fn register(controlled: bool) -> Self {
        Self(!controlled && unsafe { SetConsoleCtrlHandler(Some(interrupt), 1) } != 0)
    }
}
impl Drop for InterruptGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                SetConsoleCtrlHandler(Some(interrupt), 0);
            }
        }
    }
}
fn stopping(stop: &AtomicBool) -> bool {
    stop.load(Ordering::Acquire) || INTERRUPTED.load(Ordering::Acquire)
}
const USAGE: &str = "winopt apps
  list [--category AD] [--preset AD] [--search METİN] [--installed] [--no-status] | list --json
  presets | validate | history [--log-dir KLASÖR] [--json]
  install KİMLİK... [--preset AD] [--scope user|machine]
  uninstall KİMLİK...
  upgrade [KİMLİK... | --all] [--include-unknown] | upgrade --json
  export -o DOSYA [--others]
  import -i DOSYA [--scope user|machine]
  installed [--search METİN] [--kind MSI|Win32|Store] [--size] [--json]
  remove-installed KİMLİK --dry-run|--yes
  update-check [--previous] [--json] | update-install [--previous] --yes
  update-open [--previous] --expected SÜRÜM SHA256 --yes
İşlem seçenekleri: --dry-run (yalnızca önizleme), --yes (onay), --log-dir KLASÖR
Ctrl+C kuyruğu durdurur. Tamamlanan paketler yeniden denetlenir.
Katalog dışı kimlikler: winget:Üretici.Uygulama veya msstore:9XXXXXXXXXXX";

#[derive(Default)]
struct Options {
    cmd: String,
    ids: Vec<String>,
    preset: Option<String>,
    category: Option<String>,
    search: Option<String>,
    scope: Option<String>,
    output: Option<String>,
    input: Option<String>,
    catalog: Option<PathBuf>,
    logs: Option<PathBuf>,
    installed: bool,
    no_status: bool,
    dry: bool,
    yes: bool,
    all: bool,
    unknown: bool,
    others: bool,
    json: bool,
    snapshot: Option<String>,
    file_hash: Option<String>,
}
fn parse(args: &[String]) -> Result<Options> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .filter(|s| !s.starts_with('-') && !s.trim().is_empty())
                .cloned()
                .ok_or_else(|| format!("{arg} bir değer bekliyor"))
        };
        match arg.as_str() {
            "--snapshot" if o.snapshot.is_none() => o.snapshot = Some(value()?),
            "--preset" => o.preset = Some(value()?),
            "--category" => o.category = Some(value()?),
            "--search" => o.search = Some(value()?),
            "--scope" => {
                let scope = value()?.to_ascii_lowercase();
                if !matches!(scope.as_str(), "user" | "machine") {
                    return Err("--scope machine veya user olmalı".into());
                }
                o.scope = Some(scope);
            }
            "--log-dir" => o.logs = Some(value()?.into()),
            "--catalog-dir" => o.catalog = Some(value()?.into()),
            "--input" | "-i" => o.input = Some(value()?),
            "--output" | "-o" => o.output = Some(value()?),
            "--installed" => o.installed = true,
            "--no-status" => o.no_status = true,
            "--dry-run" => o.dry = true,
            "--yes" | "-y" => o.yes = true,
            "--all" => o.all = true,
            "--include-unknown" => o.unknown = true,
            "--others" => o.others = true,
            "--json" if !o.json => o.json = true,
            "--help" | "-h" => o.cmd = "help".into(),
            s if s.starts_with('-') => return Err(format!("Bilinmeyen seçenek: {s}")),
            s if o.cmd.is_empty() => o.cmd = s.to_ascii_lowercase(),
            s => o.ids.extend(
                s.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            ),
        }
    }
    let cmd = o.cmd.as_str();
    if let Some(hash) = &o.snapshot
        && (!matches!(cmd, "install" | "import" | "uninstall" | "upgrade")
            || (hash == "new" && (!o.dry || o.yes))
            || (hash != "new"
                && (hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))))
    {
        return Err("Önizleme özeti geçersiz.".into());
    }
    if (o.json
        && (!matches!(cmd, "upgrade" | "list" | "history")
            || o.installed
            || o.no_status
            || o.category.is_some()
            || o.preset.is_some()
            || o.search.is_some()
            || o.all
            || o.yes
            || o.dry
            || !o.ids.is_empty()
            || o.snapshot.is_some()))
        || (o.all && (cmd != "upgrade" || !o.ids.is_empty()))
        || (o.unknown && cmd != "upgrade")
        || (o.preset.is_some() && !matches!(cmd, "list" | "install"))
        || (o.scope.is_some() && !matches!(cmd, "install" | "import"))
        || ((o.installed || o.no_status || o.category.is_some() || o.search.is_some())
            && cmd != "list")
        || ((o.others || o.output.is_some()) && cmd != "export")
        || (o.input.is_some() && cmd != "import")
        || (!o.ids.is_empty() && !matches!(cmd, "install" | "uninstall" | "upgrade"))
        || ((o.yes || o.dry) && !matches!(cmd, "install" | "uninstall" | "upgrade" | "import"))
    {
        return Err(format!("Seçenekler uyuşmuyor.\n{USAGE}"));
    }
    Ok(o)
}

#[derive(Deserialize, Serialize, Clone, Debug)]
struct Package {
    id: String,
    source: String,
    #[serde(skip)]
    version: Option<String>,
}
fn valid(id: &str, source: &str) -> bool {
    match source {
        "winget" => {
            id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c))
        }
        "msstore" => {
            id.len() == 12
                && id
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        }
        _ => false,
    }
}
impl App {
    fn packages(&self) -> impl Iterator<Item = Package> + '_ {
        [("winget", &self.winget), ("msstore", &self.msstore)]
            .into_iter()
            .filter_map(|(source, id)| {
                Some(Package {
                    id: id.clone()?,
                    source: source.into(),
                    version: None,
                })
            })
    }
}
impl Catalog {
    fn load(dir: Option<&Path>) -> Result<Self> {
        let mut out = Self::default();
        let default = env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("catalogs")
            .join("apps");
        if let Some(dir) = dir.or_else(|| default.is_dir().then_some(default.as_path())) {
            let mut paths = fs::read_dir(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .map(|e| e.map(|e| e.path()))
                .collect::<io::Result<Vec<_>>>()
                .map_err(|e| e.to_string())?;
            paths.sort();
            for path in paths.iter().filter(|p| {
                p.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("json"))
            }) {
                let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
                let cat: Catalog = serde_json::from_str(text.trim_start_matches('\u{feff}'))
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                out.apps.extend(cat.apps);
                out.presets.extend(cat.presets);
            }
        } else {
            out = serde_json::from_str(include_str!("../../catalogs/apps/uygulamalar.json"))
                .map_err(|e| e.to_string())?;
        }
        out.validate()?;
        Ok(out)
    }

    fn validate(&self) -> Result<()> {
        let (mut ids, mut packages, mut presets) = (HashSet::new(), HashSet::new(), HashSet::new());
        if self.apps.is_empty() {
            return Err("Uygulama kataloğu boş.".into());
        }
        for a in &self.apps {
            if !valid(&a.id, "winget")
                || !ids.insert(a.id.to_ascii_lowercase())
                || a.name.trim().is_empty()
                || a.category.trim().is_empty()
                || (a.packages().next().is_none()
                    && a.homepage.as_deref().is_none_or(|s| s.trim().is_empty()))
                || !matches!(a.scope.as_deref(), None | Some("user" | "machine" | "any"))
                || a.packages().any(|p| {
                    !valid(&p.id, &p.source) || !packages.insert(p.id.to_ascii_lowercase())
                })
            {
                return Err(format!("Geçersiz veya yinelenen uygulama: {}", a.id));
            }
        }
        for p in &self.presets {
            if p.id.is_empty()
                || !presets.insert(p.id.to_ascii_lowercase())
                || p.apps
                    .iter()
                    .any(|id| !ids.contains(&id.to_ascii_lowercase()))
            {
                return Err(format!("Geçersiz hazır paket: {}", p.id));
            }
            self.resolve_inner(&p.apps, false)?;
        }
        Ok(())
    }

    fn preset(&self, id: &str) -> Result<&Preset> {
        self.presets
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .ok_or_else(|| format!("Bilinmeyen hazır paket: {id}"))
    }
    fn by_package(&self, id: &str) -> Option<&App> {
        self.apps
            .iter()
            .find(|a| a.packages().any(|p| p.id.eq_ignore_ascii_case(id)))
    }
    fn resolve(&self, ids: &[String]) -> Result<Vec<Job<'_>>> {
        self.resolve_inner(ids, true)
    }
    fn resolve_inner(&self, ids: &[String], show_manual: bool) -> Result<Vec<Job<'_>>> {
        let mut jobs = Vec::new();
        let (mut seen, mut groups) = (HashSet::new(), HashSet::new());
        for id in ids {
            let (src, key) = id.split_once(':').map_or((None, id.as_str()), |(s, k)| {
                (Some(s.to_ascii_lowercase()), k)
            });
            if let Some(s) = &src
                && !valid(key, s)
            {
                return Err(format!("Geçersiz paket: {id}"));
            }
            let app = if src.is_none() {
                self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(key))
            } else {
                None
            }
            .or_else(|| self.by_package(key));
            let package = if let Some(source) = src {
                Some(Package {
                    id: key.into(),
                    source,
                    version: None,
                })
            } else {
                let a = app.ok_or_else(|| format!("Bilinmeyen uygulama: {id}"))?;
                a.packages()
                    .find(|p| p.id.eq_ignore_ascii_case(key))
                    .or_else(|| a.packages().next())
            };
            let Some(pkg) = package else {
                if show_manual {
                    println!(
                        "ELLE • {id} • {}",
                        app.and_then(|a| a.homepage.as_deref()).unwrap_or_default()
                    );
                }
                continue;
            };
            if !seen.insert(pkg.id.to_ascii_lowercase()) {
                continue;
            }
            if let Some(g) = app.and_then(|a| a.exclusive_group.as_ref())
                && !groups.insert(g)
            {
                return Err(format!("Çelişen seçim: {g}"));
            }
            jobs.push(Job { app, pkg });
        }
        Ok(jobs)
    }
}

struct Job<'a> {
    app: Option<&'a App>,
    pkg: Package,
}
type Inventory = BTreeMap<String, Package>;
fn parse_export(v: &Value) -> Result<Inventory> {
    let mut items = Inventory::new();
    for src in v["Sources"]
        .as_array()
        .ok_or("WinGet kaynakları okunamadı")?
    {
        let source = src["SourceDetails"]["Name"]
            .as_str()
            .unwrap_or("winget")
            .to_ascii_lowercase();
        for p in src["Packages"]
            .as_array()
            .ok_or("WinGet paketleri okunamadı")?
        {
            let id = p["PackageIdentifier"]
                .as_str()
                .ok_or("WinGet kimliği eksik")?;
            items.insert(
                id.to_ascii_lowercase(),
                Package {
                    id: id.into(),
                    source: source.clone(),
                    version: p["Version"].as_str().map(str::to_owned),
                },
            );
        }
    }
    Ok(items)
}

fn read_json(path: &Path) -> Result<Value> {
    let s = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

fn export(cat: &Catalog, inventory: &Inventory, others: bool) -> Value {
    let mut apps = Vec::new();
    let mut packages = Vec::new();
    for p in inventory.values() {
        if let Some(a) = cat.by_package(&p.id) {
            apps.push(&a.id);
        } else if others && valid(&p.id, &p.source) {
            packages.push(p);
        }
    }
    json!({"format":"winopt-appset/1","createdAt":Local::now().to_rfc3339(),"apps":apps,"packages":packages})
}

fn import(cat: &Catalog, v: &Value) -> Result<Vec<String>> {
    let mut res = Vec::new();
    let packages = if v.get("Sources").is_some() {
        parse_export(v)?.into_values().collect::<Vec<_>>()
    } else {
        if v["format"] != "winopt-appset/1" {
            return Err("Desteklenmeyen dosya biçimi".into());
        }
        if let Some(apps) = v.get("apps") {
            for id in
                serde_json::from_value::<Vec<String>>(apps.clone()).map_err(|e| e.to_string())?
            {
                if cat.apps.iter().any(|a| a.id.eq_ignore_ascii_case(&id)) {
                    res.push(id);
                } else {
                    eprintln!("Bilinmeyen kimlik atlandı: {id}");
                }
            }
        }
        serde_json::from_value(v.get("packages").cloned().unwrap_or_else(|| json!([])))
            .map_err(|e| e.to_string())?
    };
    for p in packages {
        if !valid(&p.id, &p.source) {
            return Err(format!("Geçersiz paket veya kaynak: {}", p.id));
        }
        res.push(format!("{}:{}", p.source, p.id));
    }
    Ok(res)
}

fn winget(args: &[&str]) -> Result<Output> {
    let path = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Kullanıcı klasörü bulunamadı")?)
        .join(r"Microsoft\WindowsApps\winget.exe");
    let exe = if path.is_file() {
        path
    } else {
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .map(|p| p.join("winget.exe"))
            .find(|p| p.is_file())
            .ok_or("WinGet bulunamadı. Uygulama Yükleyicisi'ni güncelleyin.")?
    };
    Command::new(exe)
        .args(args)
        .args(["--accept-source-agreements", "--disable-interactivity"])
        .output()
        .map_err(|e| format!("WinGet başlatılamadı: {e}"))
}
fn code(out: &Output) -> u32 {
    out.status.code().unwrap_or(-1) as u32
}
fn error(out: &Output) -> String {
    let msg = if out.stderr.is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    format!(
        "WinGet 0x{:08X} • {}",
        code(out),
        String::from_utf8_lossy(msg)
            .trim()
            .lines()
            .last()
            .unwrap_or_default()
    )
}
fn inventory() -> Result<Inventory> {
    inventory_with(winget, None)
}
type Runner = fn(&[&str]) -> Result<Output>;
fn inventory_with(run: Runner, token: Option<u128>) -> Result<Inventory> {
    let dir = if let Some(token) = token {
        crate::overview::export_dir(std::process::id(), token)
    } else {
        env::temp_dir().join(format!(
            "winopt-{}-{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ))
    };
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("inventory.json");
    let result = (|| {
        let out = run(&[
            "export",
            "-o",
            path.to_str().ok_or("Geçersiz geçici yol")?,
            "--include-versions",
        ])?;
        if !out.status.success() {
            return Err(error(&out));
        }
        parse_export(&read_json(&path)?)
    })();
    let _ = fs::remove_file(path);
    let _ = fs::remove_dir(dir);
    result
}

fn upgrade_rows(table: &str) -> BTreeMap<String, Upgrade> {
    let mut upgrades = BTreeMap::new();
    let mut lines = table.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim().len() < 10 || !line.trim().bytes().all(|b| b == b'-') {
            continue;
        }
        while let Some(row) = lines.peek() {
            let cols = row.split_whitespace().collect::<Vec<_>>();
            let [name @ .., id, current, target, source] = cols.as_slice() else {
                break;
            };
            if cols.len() < 5 {
                break;
            }
            if valid(id, source) {
                upgrades.insert(
                    id.to_ascii_lowercase(),
                    Upgrade {
                        name: name.join(" "),
                        id: (*id).into(),
                        source: (*source).into(),
                        current: (*current).into(),
                        target: (*target).into(),
                    },
                );
            }
            lines.next();
        }
    }
    upgrades
}

fn parse_table(table: &str) -> Inventory {
    upgrade_rows(table)
        .into_iter()
        .map(|(key, row)| {
            (
                key,
                Package {
                    id: row.id,
                    source: row.source,
                    version: Some(row.target),
                },
            )
        })
        .collect()
}
fn upgrades(unknown: bool) -> Result<String> {
    upgrades_with(unknown, winget)
}
fn upgrades_with(unknown: bool, run: Runner) -> Result<String> {
    let mut args = vec!["list", "--upgrade-available"];
    if unknown {
        args.push("--include-unknown");
    }
    let mut out = run(&[args.as_slice(), &["--output-locale", "en-US"]].concat())?;
    if code(&out) == 0x8A150002 {
        out = run(&args)?;
    }
    if code(&out) == 0x8A150014 {
        return Ok(String::new());
    }
    if !out.status.success() {
        return Err(error(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// Background lookups never accept agreements or resolve an executable via PATH.
fn passive(args: &[&str]) -> Result<Output> {
    // Avoid launching a user-controlled app alias automatically from an elevated process.
    if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 } {
        return Err("WinGet özetini görmek için WinOpt’u normal kullanıcı olarak açın.".into());
    }
    let exe = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Kullanıcı klasörü bulunamadı.")?)
        .join(r"Microsoft\WindowsApps\winget.exe");
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if args != ["--version"] {
        cmd.arg("--disable-interactivity");
    }
    cmd.output()
        .map_err(|e| format!("WinGet başlatılamadı. {e}"))
}
fn upgrade_count(table: &str) -> Result<usize> {
    if table.is_empty() {
        return Ok(0);
    }
    let rows = upgrade_rows(table);
    if rows.is_empty() {
        Err("Güncelleme listesi okunamadı.".into())
    } else {
        Ok(rows.len())
    }
}
pub(crate) fn overview() -> Result<()> {
    let cat = Catalog::load(None)?;
    let mut summary = crate::overview::Packages {
        total: cat.apps.len(),
        presets: cat.presets.len(),
        ..Default::default()
    };
    match passive(&["--version"]) {
        Ok(out) if out.status.success() => {
            let version = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !version.is_empty() {
                summary.version = Some(version);
            }
            let token = env::var(crate::overview::TOKEN)
                .ok()
                .and_then(|s| s.parse().ok());
            match inventory_with(passive, token) {
                Ok(installed) => {
                    summary.installed = Some(
                        cat.apps
                            .iter()
                            .filter(|a| {
                                a.packages()
                                    .any(|p| installed.contains_key(&p.id.to_ascii_lowercase()))
                            })
                            .count(),
                    )
                }
                Err(e) => summary.problems.push(format!("Kurulu paketler • {e}")),
            }
            match upgrades_with(false, passive).and_then(|t| upgrade_count(&t)) {
                Ok(n) => summary.upgrades = Some(n),
                Err(e) => summary.problems.push(format!("Güncellemeler • {e}")),
            }
        }
        Ok(out) => summary.problems.push(error(&out)),
        Err(e) => summary.problems.push(e),
    }
    serde_json::to_writer(io::stdout().lock(), &summary).map_err(|e| e.to_string())
}
#[test]
fn overview_distinguishes_missing_and_empty_package_data() {
    assert_eq!(upgrade_count("").unwrap(), 0);
    assert!(upgrade_count("unrecognized format").is_err());
    assert_eq!(
        upgrade_count(
            "Name Id Version Available Source\n----------------------\nApp Test.App 1 2 winget"
        )
        .unwrap(),
        1
    );
}
fn list(cat: &Catalog, o: &Options) -> Result<()> {
    let preset = o.preset.as_ref().map(|id| cat.preset(id)).transpose()?;
    let installed = if o.installed || !o.no_status {
        match inventory() {
            Ok(i) => i,
            Err(e) if !o.installed => {
                eprintln!("Kurulu durumları alınamadı: {e}");
                Inventory::new()
            }
            Err(e) => return Err(e),
        }
    } else {
        Inventory::new()
    };
    let mut count = 0;
    for a in &cat.apps {
        if preset.is_some_and(|p| !p.apps.iter().any(|id| id.eq_ignore_ascii_case(&a.id)))
            || o.category
                .as_ref()
                .is_some_and(|s| !a.category.to_lowercase().contains(&s.to_lowercase()))
            || o.search.as_ref().is_some_and(|s| {
                ![
                    &a.id,
                    &a.name,
                    a.winget.as_deref().unwrap_or_default(),
                    a.msstore.as_deref().unwrap_or_default(),
                    a.description.as_deref().unwrap_or_default(),
                ]
                .iter()
                .any(|v| v.to_lowercase().contains(&s.to_lowercase()))
            })
        {
            continue;
        }
        let found = a
            .packages()
            .any(|p| installed.contains_key(&p.id.to_ascii_lowercase()));
        if o.installed && !found {
            continue;
        }
        let marker = if found { "*" } else { " " };
        let src = if a.winget.is_some() {
            ""
        } else if a.msstore.is_some() {
            " [Store]"
        } else {
            " [elle]"
        };
        println!(
            "{marker} {:18} {}{src} • {} • {}",
            a.id,
            a.name,
            a.category,
            a.description.as_deref().unwrap_or_default()
        );
        if let Some(note) = &a.note {
            println!(" ! {note}");
        }
        count += 1;
    }
    println!("{count} uygulama");
    Ok(())
}

fn logs(o: &Options) -> Vec<PathBuf> {
    if let Some(dir) = &o.logs {
        return vec![dir.clone()];
    }
    ["ProgramData", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|p| PathBuf::from(p).join(r"WinOpt\logs\apps"))
        .collect()
}
fn history(o: &Options) -> Result<()> {
    if o.json {
        let report = app_history::read(logs(o))?;
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    for dir in logs(o) {
        let path = dir.join("history.jsonl");
        if path.exists() {
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            for row in text.lines().rev() {
                if let Ok(v) = serde_json::from_str::<Value>(row) {
                    let field = |key: &str| v[key].as_str().unwrap_or("");
                    println!(
                        "{} • {} • {} • {} • {}",
                        field("time"),
                        field("op"),
                        field("key"),
                        field("outcome"),
                        field("message")
                    );
                }
            }
        }
    }
    Ok(())
}

fn confirmed() -> Result<()> {
    if !io::stdin().is_terminal() {
        return Err("Etkileşimli terminal gerekli. Onaylamak için --yes kullanın.".into());
    }
    print!("Devam edilsin mi? (e/h) ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut s = String::new();
    io::stdin().read_line(&mut s).map_err(|e| e.to_string())?;
    if matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "e" | "evet" | "yes" | "y"
    ) {
        Ok(())
    } else {
        Err("İptal edildi.".into())
    }
}

fn execute(
    op: &str,
    job: &Job<'_>,
    o: &Options,
    log: &Path,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(Output, u32)> {
    let pkg = &job.pkg;
    let scope = o
        .scope
        .as_deref()
        .or_else(|| job.app.and_then(|a| a.scope.as_deref()));
    let mut args = vec![
        op,
        "--id",
        &pkg.id,
        "--exact",
        "--source",
        &pkg.source,
        "--silent",
        "--log",
        log.to_str().ok_or("Geçersiz günlük yolu")?,
    ];
    if op != "uninstall" {
        args.push("--accept-package-agreements");
    }
    if op == "install"
        && pkg.source == "winget"
        && let Some(s @ ("machine" | "user")) = scope
    {
        args.extend(["--scope", s]);
    }
    if op == "upgrade" && o.unknown {
        args.push("--include-unknown");
    }
    let mut retries = HashSet::new();
    loop {
        let out = winget(&args)?;
        let kind = match code(&out) {
            0x8A150008 => "İndirme başarısız",
            0x8A150102 | 1618 => "Başka bir kurulum sürüyor",
            _ => return Ok((out, retries.len() as u32 + 1)),
        };
        if !retries.insert(kind) {
            return Ok((out, retries.len() as u32 + 1));
        }
        println!("{kind}. 20 saniye içinde tekrar denenecek.");
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(200));
            if stopping(stop) {
                return Ok((out, retries.len() as u32));
            }
        }
    }
}

fn verified(op: &str, old: Option<&Package>, now: Option<&Package>) -> bool {
    let version = |p: &Package| {
        p.version
            .as_deref()
            .unwrap_or_default()
            .trim()
            .trim_end_matches(".0")
            .to_ascii_lowercase()
    };
    match op {
        "install" => now.is_some(),
        "uninstall" => now.is_none(),
        "upgrade" => now.is_some_and(|p| {
            !version(p).is_empty() && old.is_some_and(|prev| version(prev) != version(p))
        }),
        _ => false,
    }
}

fn plan_digest(op: &str, jobs: &[Job<'_>], o: &Options, before: &Inventory) -> Result<String> {
    let plan: Vec<_> = jobs
        .iter()
        .map(|j| {
            let installed = before.get(&j.pkg.id.to_ascii_lowercase());
            (
                &j.pkg.id,
                &j.pkg.source,
                &j.pkg.version,
                j.app.map(|a| (&a.id, &a.scope, &a.note)),
                installed.map(|p| (&p.id, &p.source, &p.version)),
            )
        })
        .collect();
    let data = serde_json::to_vec(&(op, &o.cmd, &o.scope, o.unknown, &o.file_hash, plan))
        .map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(data)))
}

fn verify_plan(op: &str, jobs: &[Job<'_>], o: &Options, before: &Inventory) -> Result<()> {
    let Some(expected) = &o.snapshot else {
        return Ok(());
    };
    let digest = plan_digest(op, jobs, o, before)?;
    if expected == "new" && o.dry && !o.yes {
        println!("Önizleme özeti • {digest}");
    } else if expected != &digest {
        return Err("Dosya, paket listesi veya kurulu sürümler değişti. Tekrar önizleyin.".into());
    }
    Ok(())
}

pub(crate) fn queue_stop(controlled: bool) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if controlled {
        let flag = stop.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut byte = [0];
            if io::stdin().read_exact(&mut byte).is_err() || byte == [1] {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        });
    }
    stop
}
fn queue(op: &str, jobs: Vec<Job<'_>>, o: &Options) -> Result<()> {
    if jobs.is_empty() {
        verify_plan(op, &jobs, o, &Inventory::new())?;
        println!("Yapılacak bir şey yok.");
        return Ok(());
    }
    let before = inventory()?;
    verify_plan(op, &jobs, o, &before)?;
    let mut pending = Vec::new();
    let verb = match op {
        "install" => "KURULACAK",
        "upgrade" => "GÜNCELLENECEK",
        _ => "KALDIRILACAK",
    };
    for job in jobs {
        let pkg = &job.pkg;
        let present = before.contains_key(&pkg.id.to_ascii_lowercase());
        if present == (op == "install") {
            println!(
                "ATLANDI • {} • {}",
                pkg.id,
                if present {
                    "Zaten kurulu"
                } else {
                    "Kurulu değil"
                }
            );
            continue;
        }
        let scope = if op == "install" && pkg.source == "winget" {
            match o
                .scope
                .as_deref()
                .or_else(|| job.app.and_then(|a| a.scope.as_deref()))
            {
                Some("user") => " • Bu hesap",
                Some("machine") => " • Tüm kullanıcılar",
                _ => "",
            }
        } else {
            ""
        };
        let target = pkg
            .version
            .as_deref()
            .filter(|_| op == "upgrade")
            .map(|v| format!(" • {v}"))
            .unwrap_or_default();
        println!("{verb} • {} ({}){scope}{target}", pkg.id, pkg.source);
        if let Some(note) = job.app.and_then(|a| a.note.as_ref()) {
            println!(" ! {note}");
        }
        pending.push(job);
    }
    if pending.is_empty() {
        return Ok(());
    }
    if o.dry {
        println!("{} işlem planlandı. Hiçbir şey yapılmadı.", pending.len());
        return Ok(());
    }
    if op != "uninstall" {
        println!(
            "Devam ederseniz WinGet kaynak ve paket lisans sözleşmeleri kabul edilir. UAC onayı istenebilir."
        );
    }
    if !o.yes {
        confirmed()?;
    }
    let (dir, mut history) = logs(o)
        .into_iter()
        .find_map(|d| {
            fs::create_dir_all(&d).ok()?;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(d.join("history.jsonl"))
                .ok()?;
            Some((d, file))
        })
        .ok_or("Uygulama günlüğü açılamadı.")?;
    let mut failures = 0;
    let mut changed = Vec::new();
    let controlled = env::var_os("WINOPT_QUEUE_PIPE").is_some();
    let _guard = InterruptGuard::register(controlled);
    let mut cancelled = false;
    let stop = queue_stop(controlled);
    let total = pending.len();
    for (index, job) in pending.into_iter().enumerate() {
        if stopping(&stop) {
            println!("Kuyruk durduruldu. {} paket başlatılmadı.", total - index);
            break;
        }
        if controlled {
            eprintln!("WINOPT_STEP {index} {total}");
        }
        let pkg = &job.pkg;
        let log = dir.join(format!(
            "{}-{op}-{}.log",
            Local::now().format("%Y%m%d-%H%M%S%.3f"),
            pkg.id
        ));
        println!("WinGet {op} • {}", pkg.id);
        let start = Instant::now();
        let (out, attempts) = execute(op, &job, o, &log, &stop)?;
        let status = code(&out);
        let outcome = match status {
            0 => "Done",
            0x8A150109 | 0x8A15010B | 3010 | 1641 => "DoneRebootRequired",
            0x8A150061 | 0x8A15010D if op == "install" => "Skipped",
            0x8A15002B if op == "upgrade" => "Skipped",
            0x8A150014 if op == "uninstall" => "Skipped",
            1602 | 0x800704C7 | 0xC000013A => "Cancelled",
            _ if INTERRUPTED.load(Ordering::Acquire) => "Cancelled",
            _ => "Failed",
        };
        let message = match outcome {
            "Done" => "WinGet tamamlandı".to_owned(),
            "DoneRebootRequired" => "Yeniden başlatma gerekiyor.".to_owned(),
            "Skipped" => "İşlem atlandı.".to_owned(),
            _ => error(&out),
        };
        println!("{message}");
        let row = json!({"time":Local::now().to_rfc3339(),"op":op,"verification":false,"key":job.app.map_or(&pkg.id,|a|&a.id),"package":pkg.id,"source":pkg.source,"outcome":outcome,"exitCode":format!("0x{status:08X}"),"attempts":attempts,"seconds":start.elapsed().as_secs_f64(),"message":message,"log":log});
        writeln!(history, "{row}").map_err(|e| e.to_string())?;
        match outcome {
            "Done" | "DoneRebootRequired" => changed.push(row),
            "Cancelled" => {
                cancelled = true;
                break;
            }
            "Failed" => failures += 1,
            _ => (),
        }
    }
    if !changed.is_empty() {
        let after = inventory();
        if let Err(reason) = &after {
            eprintln!("Kurulu paketler yeniden okunamadı. {reason}");
        }
        for mut row in changed {
            let id = row["package"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !after
                .as_ref()
                .is_ok_and(|now| verified(op, before.get(&id), now.get(&id)))
            {
                failures += 1;
                row["outcome"] = json!("Unverified");
                row["message"] = if after.is_err() {
                    json!("Kurulu paketler yeniden okunamadı. İşlem doğrulanamadı.")
                } else {
                    json!("WinGet işlem sonucu doğrulanamadı")
                };
                row["verification"] = json!(true);
                writeln!(history, "{row}").map_err(|e| e.to_string())?;
                eprintln!("{id} işlem sonucu doğrulanamadı.");
            }
        }
    }
    println!("Geçmiş: {}", dir.join("history.jsonl").display());
    if failures > 0 {
        Err(format!("{failures} işlem başarısız veya doğrulanamadı."))
    } else if cancelled || INTERRUPTED.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("installed" | "remove-installed") => return installed::run(args),
        Some("update-check" | "update-install" | "update-open") => return portable::run(args),
        _ => {}
    }
    let mut o = parse(args)?;
    match o.cmd.as_str() {
        "" | "help" => {
            println!("{USAGE}");
            return Ok(());
        }
        "history" => return history(&o),
        _ => (),
    }
    let cat = Catalog::load(o.catalog.as_deref())?;
    match o.cmd.as_str() {
        "validate" => println!(
            "{} uygulama, {} hazır paket • geçerli",
            cat.apps.len(),
            cat.presets.len()
        ),
        "presets" => {
            for p in &cat.presets {
                println!(
                    "{} • {} • {}\n  {}",
                    p.id,
                    p.title,
                    p.description.as_deref().unwrap_or_default(),
                    p.apps.join(", ")
                );
            }
        }
        "list" if o.json => {
            let mut report = Report {
                catalog: cat,
                ..Default::default()
            };
            match inventory() {
                Ok(packages) => {
                    for a in &report.catalog.apps {
                        if let Some(pkg) = a
                            .packages()
                            .find_map(|p| packages.get(&p.id.to_ascii_lowercase()))
                        {
                            report
                                .installed
                                .insert(a.id.clone(), pkg.version.clone().unwrap_or_default());
                        }
                    }
                }
                Err(e) => report.error = Some(e),
            }
            println!(
                "{}",
                serde_json::to_string(&report).map_err(|e| e.to_string())?
            );
        }
        "list" => return list(&cat, &o),
        "export" => {
            let path = Path::new(o.output.as_ref().ok_or("export için -o DOSYA gerekli")?);
            let set = export(&cat, &inventory()?, o.others);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let file =
                fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
            serde_json::to_writer_pretty(file, &set).map_err(|e| e.to_string())?;
            println!(
                "{} katalog uygulaması • {} ek paket",
                set["apps"].as_array().map_or(0, Vec::len),
                set["packages"].as_array().map_or(0, Vec::len)
            );
            println!("Uygulama listesi yazıldı: {}", path.display());
        }
        "import" => {
            let path = Path::new(o.input.as_ref().ok_or("import için -i DOSYA gerekli")?);
            let raw = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
                .map_err(|e| e.to_string())?;
            o.file_hash = Some(format!("{:x}", Sha256::digest(raw.as_bytes())));
            let ids = import(&cat, &value)?;
            return queue("install", cat.resolve(&ids)?, &o);
        }
        "install" | "uninstall" => {
            let mut ids = o.ids.clone();
            if let Some(id) = &o.preset {
                ids.extend(cat.preset(id)?.apps.clone());
            }
            if ids.is_empty() {
                return Err("Uygulama kimliği gerekli.".into());
            }
            return queue(&o.cmd, cat.resolve(&ids)?, &o);
        }
        "upgrade" => {
            let mut jobs = cat.resolve(&o.ids)?;
            let table = upgrades(o.unknown)?;
            if o.json {
                let rows = upgrade_rows(&table).into_values().collect::<Vec<_>>();
                println!(
                    "{}",
                    serde_json::to_string(&rows).map_err(|e| e.to_string())?
                );
                return Ok(());
            }
            println!("{}", table.trim());
            let available = parse_table(&table);
            if !o.all && o.ids.is_empty() {
                for pkg in available.values() {
                    println!("Paket • {}:{} • Güncelleme var", pkg.source, pkg.id);
                }
                return Ok(());
            }
            if o.all {
                jobs = available
                    .into_values()
                    .map(|pkg| Job {
                        app: cat.by_package(&pkg.id),
                        pkg,
                    })
                    .collect();
            } else {
                jobs.retain_mut(|j| {
                    let Some(pkg) = available
                        .get(&j.pkg.id.to_ascii_lowercase())
                        .filter(|p| p.source == j.pkg.source)
                    else {
                        return false;
                    };
                    j.pkg.version.clone_from(&pkg.version);
                    true
                });
            }
            return queue("upgrade", jobs, &o);
        }
        other => return Err(format!("Bilinmeyen apps komutu: {other}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn catalog() -> Catalog {
        let cat: Catalog =
            serde_json::from_str(include_str!("../../catalogs/apps/uygulamalar.json")).unwrap();
        cat.validate().unwrap();
        cat
    }
    #[test]
    fn catalog_report_options_are_read_only() {
        for flag in ["--all", "--yes", "--dry-run", "--installed", "--no-status"] {
            assert!(parse(&["list".into(), "--json".into(), flag.into()]).is_err());
        }
        assert!(parse(&["list".into(), "--all".into()]).is_err());
        assert!(parse(&["list".into(), "--json".into()]).is_ok());
    }
    #[test]
    fn preset_resolution_and_conflicts() {
        let cat = catalog();
        assert!(
            !cat.resolve(&cat.preset("temel").unwrap().apps)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            cat.resolve(&["chrome".into(), "Google.Chrome".into()])
                .unwrap()
                .len(),
            1
        );
        let firefox = cat
            .apps
            .iter()
            .filter(|a| a.exclusive_group.as_deref() == Some("firefox"))
            .map(|a| a.id.clone())
            .collect::<Vec<_>>();
        assert!(cat.resolve(&firefox).is_err());
    }
    #[test]
    fn prevent_unsafe_or_ambiguous_arguments() {
        let cat = catalog();
        for id in ["winget:--all", "winget:a b", "msstore:abc", "evil:Some.App"] {
            assert!(cat.resolve(&[id.into()]).is_err());
        }
        for args in [
            ["upgrade", "--all", "chrome"],
            ["install", "--scope", "--yes"],
            ["uninstall", "--preset", "temel"],
        ] {
            assert!(parse(&args.map(str::to_owned)).is_err());
        }
    }
    #[test]
    fn approval_covers_operation_source_scope_file_and_installed_version() {
        let mut options = Options {
            cmd: "import".into(),
            file_hash: Some("a".into()),
            ..Default::default()
        };
        let mut jobs = catalog_for_test_jobs();
        let mut before = Inventory::new();
        let mut installed = jobs[0].pkg.clone();
        installed.version = Some("1".into());
        before.insert("example.app".into(), installed);
        options.snapshot = Some(plan_digest("install", &jobs, &options, &before).unwrap());
        assert!(verify_plan("install", &jobs, &options, &before).is_ok());
        assert!(verify_plan("uninstall", &jobs, &options, &before).is_err());
        assert!(verify_plan("install", &[], &options, &before).is_err());
        options.scope = Some("user".into());
        assert!(verify_plan("install", &jobs, &options, &before).is_err());
        options.scope = None;
        options.file_hash = Some("b".into());
        assert!(verify_plan("install", &jobs, &options, &before).is_err());
        options.file_hash = Some("a".into());
        jobs[0].pkg.source = "msstore".into();
        assert!(verify_plan("install", &jobs, &options, &before).is_err());
        jobs[0].pkg.source = "winget".into();
        before.get_mut("example.app").unwrap().version = Some("2".into());
        assert!(verify_plan("install", &jobs, &options, &before).is_err());
    }
    fn catalog_for_test_jobs() -> Vec<Job<'static>> {
        vec![Job {
            app: None,
            pkg: Package {
                id: "Example.App".into(),
                source: "winget".into(),
                version: None,
            },
        }]
    }
    #[test]
    fn snapshots_must_be_unambiguous() {
        for args in [
            "import --snapshot new --yes",
            "import --snapshot new",
            "import --snapshot wrong --dry-run",
            "export --snapshot new --dry-run",
            "install --snapshot new --snapshot new --dry-run",
        ] {
            assert!(
                parse(
                    &args
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                )
                .is_err()
            );
        }
    }
    #[test]
    fn native_and_winopt_import() {
        let cat = catalog();
        let native = json!({"Sources":[{"SourceDetails":{"Name":"winget"},"Packages":[{"PackageIdentifier":"Google.Chrome","Version":"1.0"},{"PackageIdentifier":"Custom.App"}]}]});
        let list = parse_export(&native).unwrap();
        let set = export(&cat, &list, true);
        assert_eq!(set["apps"], json!(["chrome"]));
        assert_eq!(import(&cat, &set).unwrap(), ["chrome", "winget:Custom.App"]);
        assert_eq!(import(&cat, &native).unwrap().len(), 2);
    }
    #[test]
    fn scan_preserves_names_and_skips_unsupported_sources() {
        let rows = upgrade_rows(
            "Name Id Version Available Source\n--------------------\nSkip App Invalid 1 2 local\nTest Program Test.App Unknown 3.1 winget\n",
        );
        let row = &rows["test.app"];
        assert_eq!(rows.len(), 1);
        assert_eq!(row.current, "Unknown");
        assert_eq!(row.name, "Test Program");
        assert_eq!(row.target, "3.1");
    }
    #[test]
    fn upgrades_only_use_trusted_sources() {
        let table = "Name Id Version Available Source\n------------------------------\nApp Name Test.App 1 2 winget\nOther Other.App 1 2 custom\n";
        assert_eq!(parse_table(table).len(), 1);
        let mut p = parse_table(table).remove("test.app").unwrap();
        let baseline = p.clone();
        let old = Some(&baseline);
        p.version = Some("2.0.0".into());
        assert!(!verified("upgrade", old, Some(&p)));
        p.version = Some("3".into());
        assert!(verified("upgrade", old, Some(&p)));
        assert!(!verified("uninstall", old, Some(&p)));
    }
}
