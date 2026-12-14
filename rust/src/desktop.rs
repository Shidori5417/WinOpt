use crate::{
    catalog_session::{self, Choice},
    chart::Metrics,
    jobs::Job,
    pages::PAGES,
    panels::{State, catalog, fold},
    theme::*,
};
use eframe::egui::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
const GROUPS: &[(&str, &[usize])] = &[
    ("SİSTEM", &[0, 1, 33, 26, 28, 27, 21]),
    ("OPTİMİZASYON", &[22, 3, 4, 5, 2, 6, 7]),
    ("OYUN", &[17, 18]),
    ("AĞ", &[8, 9]),
    ("UYGULAMALAR", &[10, 31, 11, 12, 32]),
    ("BAKIM", &[13, 14, 15, 16, 19, 20, 29]),
    ("KURTARMA", &[24, 23, 30, 25]),
];
const ICONS: &[char] = &[
    '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '', '',
    '', '', '', '', '', '', '', '', '', '', '', '', '', '', '\u{e770}',
];
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Settings {
    auto_update: bool,
    auto_drivers: bool,
    recent: Vec<usize>,
    light: bool,
    system_theme: bool,
    stars: BTreeSet<usize>,
    slow: bool,
}
fn prefs() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WinOpt\Rust\ui.json"))
}
fn initial_theme(legacy: &str) -> Settings {
    let value = legacy.trim().trim_start_matches('\u{feff}');
    Settings {
        light: value == "Light",
        system_theme: value == "Default",
        ..Default::default()
    }
}
fn elevate(selection: Option<&str>) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let path = exe.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let args = selection.map(|s| {
        format!("{} {s}", catalog_session::FLAG)
            .encode_utf16()
            .chain([0])
            .collect::<Vec<_>>()
    });
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("runas"),
            path.as_ptr(),
            args.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            std::ptr::null(),
            1,
        ) as usize
            > 32
    }
}
fn facts() -> (String, String) {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let root = RegKey::predef(HKEY_LOCAL_MACHINE);
    let get = |path: &str, key: &str| {
        root.open_subkey(path)
            .and_then(|k| k.get_value::<String, _>(key))
            .unwrap_or_default()
    };
    let ver = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = get(ver, "CurrentBuildNumber");
    let os = if build.parse::<u32>().unwrap_or_default() >= 22000 {
        "Windows 11"
    } else {
        "Windows"
    };
    let cpu = get(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .replace("(R)", "")
    .replace("(TM)", "");
    (
        format!("{os} {}   /   {build}", get(ver, "DisplayVersion")),
        cpu.trim().into(),
    )
}
struct Request {
    page: usize,
    label: String,
    args: Vec<String>,
    preview: Option<String>,
}
struct App {
    programs: crate::installed_view::Programs,
    transfer: crate::transfer_view::Transfer,
    upgrades: crate::upgrade_view::Updates,
    apps: crate::app_view::Apps,
    files: crate::file_view::Explorer,
    cleanup: crate::cleanup_view::Cleanup,
    debloat: crate::debloat_view::Debloat,
    launch: [crate::startup_view::Launch; 2],
    security: crate::security_view::SecurityView,
    power: crate::power_view::PowerView,
    tools: crate::maintenance_view::Tools,
    backups: crate::backup_view::Backups,
    journals: crate::journal_view::Journals,
    overview: crate::overview_view::Overview,
    health: crate::health_view::Health,
    scans: [crate::advice_view::Scan; 2],
    hardware: crate::hardware_view::Hardware,
    games: crate::library_view::Games,
    versions: crate::version_view::Versions,
    dns: crate::dns_view::Dns,
    lab: crate::lab_view::Lab,
    frames: crate::frame_view::Frames,
    drivers: crate::driver_view::Drivers,
    driver_scan: bool,
    page: usize,
    states: Vec<State>,
    cats: Vec<Option<Value>>,
    finder: Vec<TweakLink>,
    query: String,
    settings: Settings,
    prev: Vec<usize>,
    next: Vec<usize>,
    metrics: Metrics,
    clock: Instant,
    sensor_due: Instant,
    sensor_since: Instant,
    suspended: bool,
    gpu: crate::gpu::Worker,
    fallback: [Option<f64>; 3],
    fallback_due: Instant,
    sensor: Option<(Instant, std::sync::mpsc::Receiver<[Option<f64>; 3]>)>,
    net: crate::traffic_view::Traffic,
    paused: bool,
    task: Option<(usize, Job)>,
    pending: Option<Request>,
    access: Option<Choice>,
    after: Option<Request>,
    admin: bool,
    notice: String,
    system: (String, String),
    monitor_error: String,
}
struct TweakLink {
    page: usize,
    id: String,
    title: String,
    key: String,
}
fn tweak_links(cats: &[Option<Value>]) -> Vec<TweakLink> {
    let mut links = Vec::new();
    for (page, cat) in cats.iter().enumerate().take(8).skip(2) {
        let Some(rows) = cat.as_ref().and_then(|c| c["tweaks"].as_array()) else {
            continue;
        };
        for row in rows {
            if let (Some(id), Some(title)) = (row["id"].as_str(), row["title"].as_str()) {
                links.push(TweakLink {
                    page,
                    id: id.into(),
                    title: title.into(),
                    key: fold(&format!("{id} {title}")),
                });
            }
        }
    }
    links
}
fn catalogs() -> Vec<Option<Value>> {
    let mut cats: Vec<_> = (0..PAGES.len()).map(catalog).collect();
    let mut combined = Vec::new();
    for c in cats[2..=7].iter().flatten() {
        for row in c["tweaks"].as_array().into_iter().flatten() {
            let mut entry = serde_json::json!({});
            for key in [
                "id",
                "title",
                "category",
                "risk",
                "breaks",
                "description",
                "exclusiveGroup",
            ] {
                entry[key] = row[key].clone();
            }
            combined.push(entry);
        }
    }
    cats[22] = Some(serde_json::json!({"tweaks":combined}));
    cats
}
fn dns_suggestion<'a>(id: &str, network: &'a Value) -> Option<&'a str> {
    network["tweaks"]
        .as_array()?
        .iter()
        .find(|row| row["id"] == id && row["exclusiveGroup"] == "dns")?["id"]
        .as_str()
}
pub(crate) fn preview(args: &[String]) -> Option<Vec<String>> {
    let mut a = args.to_vec();
    let t = args.first()?.as_str();
    match t {
        "games" if a.get(1).is_some_and(|v| v == "--watch-once") => {
            let key = match a.get(3)?.as_str() {
                "gaming" => "oyun",
                "competitive" => "rekabetci",
                _ => return None,
            };
            return Some(vec!["profiles".into(), "preview".into(), key.into()]);
        }
        "profiles" if a[1] == "apply" || a[1] == "import" => {
            a[1] = if a[1] == "apply" {
                "preview"
            } else {
                "preview-import"
            }
            .into();
            a.pop();
        }
        "apply" | "revert" | "startup" | "services" | "debloat" | "storage" | "games"
            if t != "games" || a[1] == "--gpu" =>
        {
            let k = a.iter().position(|s| s == "--yes")?;
            a[k] = "--dry-run".into();
            if matches!(
                t,
                "storage" | "apply" | "startup" | "services" | "debloat" | "games"
            ) {
                a.extend(["--snapshot".into(), "new".into()]);
            }
        }
        "profiles" if a[1] == "restore" => {
            a[1] = "diff".into();
            a.pop();
        }
        "apps"
            if matches!(
                a[1].as_str(),
                "remove-installed" | "install" | "uninstall" | "upgrade" | "import"
            ) =>
        {
            let index = a.iter().position(|arg| arg == "--yes")?;
            a[index] = "--dry-run".into();
            if a[1] != "remove-installed" {
                a.extend(["--snapshot".into(), "new".into()]);
            }
        }
        _ => return None,
    }
    if t == "profiles" && a[1] == "preview" && a.get(2).is_some_and(|s| s == "--only") {
        a[1] = "review".into();
        a.extend(["--snapshot".into(), "new".into()]);
    }
    Some(a)
}
impl App {
    fn new(ctx: &Context, resume: Option<String>) -> Self {
        fonts(ctx);
        let mut settings: Settings = prefs()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| {
                let legacy = prefs()
                    .and_then(|path| Some(path.parent()?.parent()?.join("theme.txt")))
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .unwrap_or_default();
                initial_theme(&legacy)
            });
        if settings.system_theme
            && let Some(theme) = ctx.system_theme()
        {
            settings.light = theme == Theme::Light;
        }
        settings.stars.retain(|i| *i < PAGES.len());
        let cats = catalogs();
        settings.recent.retain(|i| *i < PAGES.len());
        settings.recent.truncate(4);
        let admin = unsafe { IsUserAnAdmin() != 0 };
        let auto = resume.is_none()
            && !admin
            && cfg!(target_arch = "x86_64")
            && settings.auto_update
            && !cfg!(feature = "image");
        Palette::get(settings.light).apply(ctx, settings.light);
        let mut metrics = Metrics::default();
        metrics.sample();
        let mut app = Self {
            overview: Default::default(),
            health: Default::default(),
            scans: Default::default(),
            hardware: Default::default(),
            games: Default::default(),
            versions: Default::default(),
            dns: Default::default(),
            lab: Default::default(),
            journals: Default::default(),
            backups: Default::default(),
            programs: Default::default(),
            transfer: Default::default(),
            upgrades: Default::default(),
            apps: Default::default(),
            files: Default::default(),
            cleanup: Default::default(),
            debloat: Default::default(),
            launch: Default::default(),
            security: Default::default(),
            power: Default::default(),
            tools: Default::default(),
            frames: Default::default(),
            drivers: Default::default(),
            driver_scan: false,
            page: 0,
            states: (0..PAGES.len()).map(State::new).collect(),
            finder: tweak_links(&cats),
            cats,
            query: String::new(),
            settings,
            prev: Vec::new(),
            next: Vec::new(),
            metrics,
            clock: Instant::now(),
            sensor_due: Instant::now(),
            sensor_since: Instant::now(),
            suspended: false,
            gpu: crate::gpu::Worker::new(ctx),
            fallback: [None; 3],
            fallback_due: Instant::now(),
            sensor: None,
            net: Default::default(),
            paused: false,
            task: auto.then(|| {
                (
                    25,
                    Job::new(
                        ctx,
                        vec![
                            "apps".into(),
                            "update-install".into(),
                            "--yes".into(),
                            "--json".into(),
                        ],
                        true,
                    ),
                )
            }),
            pending: None,
            access: None,
            after: None,
            admin,
            notice: String::new(),
            system: facts(),
            monitor_error: String::new(),
        };
        if let Some(token) = resume {
            if let Some(page) = catalog_session::restore(&token, &mut app.cats, &mut app.states) {
                app.change(page);
                app.notice =
                    "Seçimler taşındı. Ayarları denetledikten sonra yeniden onaylayın.".into();
            } else {
                app.notice = "Önceki seçim doğrulanamadı. Hiçbir ayar uygulanmadı.".into();
            }
        }
        app
    }
    fn reopen_admin(&mut self, ctx: &Context) {
        if self.admin || self.task.is_some() {
            return;
        }
        let token = if (2..=7).contains(&self.page) {
            let Some(value) = self.cats[self.page]
                .as_ref()
                .and_then(|c| catalog_session::encode(c, &self.states[self.page]))
            else {
                self.notice = "Seçim taşınamadı. Mevcut pencere açık kaldı.".into();
                return;
            };
            Some(value)
        } else {
            None
        };
        if elevate(token.as_deref()) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.notice = "Yönetici oturumu açılmadı. Seçimleriniz korundu.".into();
        }
    }
    fn save_ui(&mut self, ctx: &Context) {
        Palette::get(self.settings.light).apply(ctx, self.settings.light);
        if let Some(path) = prefs()
            && let Some(parent) = path.parent()
            && let Ok(bytes) = serde_json::to_vec(&self.settings)
            && std::fs::create_dir_all(parent)
                .and_then(|_| std::fs::write(path, bytes))
                .is_ok()
        {
            return;
        }
        self.notice = "Arayüz tercihleri diske kaydedilemedi.".into();
    }
    fn change(&mut self, i: usize) {
        if (2..=7).contains(&i) {
            self.states[i].scan_due = true;
        }
        if i != 0 {
            self.overview.cancel();
        } else {
            self.overview.enter();
        }
        if (matches!(
            self.page,
            2..=8 | 10..=17 | 19..=24 | 26..=28 | 31 | 33
        ) || self.after.is_some())
            && i != self.page
            && self
                .task
                .as_ref()
                .is_some_and(|(page, job)| *page == self.page && !job.write)
        {
            // Dropping a read-only Job cancels its worker and disconnects late results.
            self.task = None;
            self.after = None;
        }
        if i == 8 {
            self.dns.refresh = true;
        }
        if i == 28 {
            self.health.refresh = !self.task.as_ref().is_some_and(|(page, _)| *page == 28);
        }
        self.hardware.refresh = i == 33;
        self.games.refresh = i == 17;
        self.drivers.refresh = i == 19;
        self.journals.refresh = i == 24;
        self.backups.refresh = i == 23;
        self.programs.refresh = i == 31;
        self.apps.refresh = i == 10;
        self.cleanup.refresh = i == 16;
        if i == 12 {
            self.debloat.enter();
        } else if self.page == 12
            && let Some((12, job)) = &self.task
            && job.queue()
        {
            job.stop();
        }
        if matches!(i, 13 | 14) {
            self.launch[i - 13].refresh = true;
        }
        self.security.refresh = i == 21;
        self.frames.refresh = i == 18 && !cfg!(feature = "image");
        self.power.refresh = i == 20;
        self.tools.refresh = i == 30;
        self.driver_scan = i == 19 && self.settings.auto_drivers && !cfg!(feature = "image");
        if !matches!(i, 0 | 25) && !cfg!(feature = "image") {
            self.settings.recent.retain(|k| *k != i);
            self.settings.recent.insert(0, i);
            self.settings.recent.truncate(4);
            if let Some(path) = prefs()
                && let Some(parent) = path.parent()
                && let Ok(bytes) = serde_json::to_vec(&self.settings)
            {
                let _ = std::fs::create_dir_all(parent).and_then(|_| std::fs::write(path, bytes));
            }
        }
        self.page = i;
        self.query.clear();
        self.paused = false;
        self.net.suspend();
        self.monitor_error.clear();
        self.fallback = [None; 3];
        self.fallback_due = Instant::now();
        if i > 1 {
            self.suspended = true;
        }
        self.sensor_due = Instant::now();
    }
    fn open(&mut self, i: usize) {
        if i == self.page {
            return;
        }
        if self.prev.len() >= 64 {
            self.prev.remove(0);
        }
        self.prev.push(self.page);
        self.next.clear();
        self.change(i)
    }
    fn start(&mut self, ctx: &Context, i: usize, args: Vec<String>, write: bool) {
        if self.task.is_some() {
            return;
        }
        self.states[i].result = None;
        self.states[i].only.clear();
        self.task = Some((i, Job::new(ctx, args, write)));
    }
    fn action(&mut self, ctx: &Context, label: &str, t: &str) {
        if self.task.is_some() {
            return;
        }
        let i = self.page;
        if matches!(
            t,
            "profiles export @" | "bench --export @" | "apps export -o @"
        ) {
            if i == 22 && self.states[i].selected.is_empty() {
                self.states[i].result = Some(Err("Kaydetmek için önce ayar seçin.".into()));
                return;
            }
            let Some(path) = crate::panels::save_path("json") else {
                return;
            };
            self.states[i].input = path;
        }
        if t == "profiles inspect @" {
            let Some(path) = crate::panels::pick(false) else {
                return;
            };
            self.states[i].input = path;
        }
        if (2..=7).contains(&i)
            && t.starts_with("apply ")
            && t.contains("--yes")
            && let Some(cat) = &self.cats[i]
        {
            match Choice::from_selection(i, cat, &self.states[i]) {
                Err(e) => {
                    self.states[i].result = Some(Err(e));
                    return;
                }
                Ok(choice) if !self.admin && !choice.restricted.is_empty() => {
                    self.access = Some(choice);
                    return;
                }
                _ => {}
            }
        }
        let args = match self.states[i].command(i, t) {
            Ok(a) => a,
            Err(e) => {
                self.states[i].result = Some(Err(e));
                return;
            }
        };
        self.dispatch(ctx, i, label, t, args)
    }
    fn dispatch(&mut self, ctx: &Context, i: usize, label: &str, t: &str, args: Vec<String>) {
        if args.iter().any(|x| x == "--yes") {
            let req = Request {
                page: i,
                label: label.into(),
                args,
                preview: None,
            };
            if let Some(mut a) = preview(&req.args) {
                if (2..=7).contains(&i) && a[0] == "apply" {
                    a.insert(1, "--review".into());
                }
                self.after = Some(req);
                self.start(ctx, i, a, false)
            } else {
                self.pending = Some(req)
            }
        } else {
            let writes = t.contains("--export")
                || t.contains("--save")
                || t.contains("--import")
                || t.contains(" backup")
                || t.contains(" export")
                || args.iter().any(|v| v == "--export");
            self.start(ctx, i, args, writes);
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if self.page == 18 && self.frames.refresh && self.task.is_none() && self.pending.is_none() {
            self.frames.refresh = false;
            self.start(
                ctx,
                18,
                vec!["frames".into(), "--json".into(), "--processes".into()],
                false,
            );
        }
        if self.task.is_none() && self.page == 19 && self.pending.is_none() {
            if self.drivers.refresh {
                self.drivers.refresh = false;
                self.start(ctx, 19, vec!["drivers".into(), "--json".into()], false);
            } else if self.driver_scan {
                self.driver_scan = false;
                let args = self.drivers.read("--scan");
                self.start(ctx, 19, args, false);
            }
        }
        if let Some((page, job)) = &self.task
            && let Some(mut r) = job.poll()
        {
            let i = *page;
            if job.write {
                self.overview.invalidate();
                if job.args.first().is_some_and(|a| a == "apps") {
                    self.upgrades.invalidate();
                    self.apps.refresh = true;
                }
                for state in &mut self.states[2..=7] {
                    state.scan_due = true;
                }
            }
            if job.args == ["measure", "--json"] {
                r = r.and_then(|raw| self.states[i].readings.record(&raw));
            }
            if job.args == ["frames", "--json", "--processes"] {
                r = r.and_then(|raw| self.frames.load_targets(&raw));
            } else if i == 18 && job.args.get(1).is_some_and(|flag| flag == "--json") {
                r = r.and_then(|raw| self.frames.load(&raw));
            }
            if let Some(mut request) = self.after.take()
                && let Ok(summary) = &r
            {
                if job.args.ends_with(&["--snapshot".into(), "new".into()]) {
                    if let Some(key) = summary
                        .lines()
                        .find_map(|s| s.strip_prefix("Önizleme özeti • "))
                        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    {
                        request.args.extend(["--snapshot".into(), key.to_string()]);
                        let details = summary
                            .lines()
                            .filter(|s| !s.starts_with("Önizleme özeti • "))
                            .collect::<Vec<_>>()
                            .join("\n");
                        request.preview = Some(match request.preview.take() {
                            Some(header) if i == 24 => format!("{header}\n\n{details}"),
                            _ => details,
                        });
                        self.pending = Some(request);
                    } else {
                        r = Err("Önizleme doğrulanamadı. İşlem başlatılmadı.".into());
                    }
                } else {
                    request.preview = Some(summary.clone());
                    self.pending = Some(request);
                }
            }
            if job.write && r.is_ok() && matches!(i, 11..=14 | 16) {
                self.states[i].selected.clear();
            }
            if i == 22 && job.args.get(1).is_some_and(|s| s == "inspect") {
                r = r.and_then(|raw| {
                    let ids: Vec<String> = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                    let page = &mut self.states[i];
                    page.selected = ids.into_iter().collect();
                    page.preset = 0;
                    page.chosen_only = true;
                    page.query.clear();
                    Ok(format!(
                        "{} ayar seçildi. Sistem değişmedi.",
                        page.selected.len()
                    ))
                })
            }
            if job.write
                && job
                    .args
                    .first()
                    .is_some_and(|cmd| matches!(cmd.as_str(), "profiles" | "apply" | "revert"))
            {
                self.scans = Default::default();
            }
            self.states[i].last = job.args.join(" ");
            if (2..=7).contains(&i)
                && job.args[0] == "audit"
                && job.args.iter().any(|s| s == "--json")
            {
                if let Some(cat) = &self.cats[i] {
                    self.states[i].receive_audit(cat, r);
                }
                ctx.request_repaint();
            } else if i == 30 && job.args.get(1).is_some_and(|s| s == "points") {
                #[cfg(feature = "image")]
                if std::env::var_os("WINOPT_VISUAL_TEST").is_some()
                    && std::env::var_os("WINOPT_SAMPLE_POINTS").is_some()
                {
                    r=Ok(r#"[{"SequenceNumber":45,"Description":"Örnek • WinOpt ayar yedeği","CreationTime":"20261213221400.000000+180"},{"SequenceNumber":42,"Description":"Örnek • Windows güncellemesi","CreationTime":"20261212092000.000000+180"}]"#.into());
                }
                self.tools.receive(r);
                ctx.request_repaint()
            } else if i == 30 {
                if job.args.get(1).is_some_and(|s| s == "point") {
                    self.tools.refresh = true;
                }
                self.states[i].result = Some(r);
                ctx.request_repaint()
            } else if i == 26 || (i == 22 && job.args.first().is_some_and(|s| s == "analysis")) {
                self.scans[usize::from(i == 22)].receive(&job.args, job.write, r);
            } else if i == 33 {
                self.hardware.receive(r);
            } else if i == 17 {
                self.games.receive(&job.args, r);
            } else if i == 25 {
                self.versions.receive(&job.args, r);
            } else if i == 8 {
                self.dns.receive(&job.args, r);
                ctx.request_repaint();
            } else if i == 27 {
                self.lab.receive(r);
                ctx.request_repaint()
            } else if i == 28 {
                self.health.receive(r)
            } else if i == 15 {
                self.files.receive(ctx, &job.args, job.write, r);
                ctx.request_repaint()
            } else if i == 16 {
                self.cleanup.receive(&job.args, job.write, r);
                ctx.request_repaint();
            } else if i == 10 {
                self.apps.receive(&job.args, job.write, r);
                ctx.request_repaint();
            } else if i == 12 {
                self.debloat.receive(&job.args, job.write, r);
                ctx.request_repaint();
            } else if matches!(i, 13 | 14) {
                self.launch[i - 13].receive(&job.args, job.write, r);
                ctx.request_repaint();
            } else if i == 11 {
                self.upgrades.receive(&job.args, job.write, r);
                ctx.request_repaint();
            } else if i == 32 {
                self.transfer.receive(&job.args, r);
                ctx.request_repaint()
            } else if i == 31 {
                self.programs.receive(&job.args, job.write, r);
                ctx.request_repaint()
            } else if i == 21 {
                self.security.receive(r);
                ctx.request_repaint()
            } else if i == 20 {
                self.power.receive(&job.args, r);
                ctx.request_repaint()
            } else if i == 23 {
                self.backups.receive(&job.args, r);
                ctx.request_repaint()
            } else if i == 24 {
                if !job.write && job.args.first().is_some_and(|s| s == "revert") {
                    self.journals.checked(r);
                } else {
                    self.journals.receive(job.write, r);
                }
                ctx.request_repaint()
            } else if i == 19 {
                self.drivers.receive(&job.args, r);
                ctx.request_repaint()
            } else {
                self.states[i].result = Some(r);
            }
            self.task = None;
            if i != self.page {
                self.notice = format!("{} ekranında sonuç hazır.", PAGES[i].name);
            }
        }
        if ctx.input(|i| i.viewport().minimized == Some(true)) || self.paused {
            self.suspended = true;
            return;
        }
        if self.page < 2 {
            if self.suspended {
                self.suspended = false;
                self.metrics.resume();
                self.metrics.sample();
                self.clock = Instant::now();
                self.sensor_since = self.clock;
                self.sensor_due = self.clock;
                self.fallback_due = self.clock;
                self.fallback = [None; 3];
            }
            let interval = Duration::from_secs(if self.settings.slow { 3 } else { 1 });
            if self.clock.elapsed() >= interval {
                self.clock = Instant::now();
                self.metrics.sample();
            }
            ctx.request_repaint_after(interval.saturating_sub(self.clock.elapsed()));
            if let Some((started, rx)) = &self.sensor {
                match rx.try_recv() {
                    Ok(_) if *started < self.sensor_since || started.elapsed() > interval * 2 => {
                        self.sensor = None;
                        self.fallback = [None; 3];
                        self.fallback_due = Instant::now();
                    }
                    Ok(sample) => {
                        self.fallback = sample;
                        self.metrics.fallback(sample);
                        self.monitor_error.clear();
                        self.fallback_due = if sample.iter().all(Option::is_none) {
                            Instant::now() + Duration::from_secs(30)
                        } else {
                            // Request a fresh reading on the next native sensor tick.
                            *started
                        };
                        self.sensor = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.sensor = None;
                        self.fallback = [None; 3];
                        self.metrics.fallback(self.fallback);
                        self.monitor_error = "Sensör sorgusu tamamlanamadı.".into();
                        self.fallback_due = Instant::now() + Duration::from_secs(30);
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => (),
                }
            }
            if let Some(s) = self.gpu.read()
                && s.requested >= self.sensor_since
            {
                let need_usage = s.usage.is_none();
                let need_temp = s.gpu.is_none() || self.page == 1;
                self.metrics.cpu_hint = s.cpu.err();
                if Instant::now() >= self.fallback_due
                    && self.sensor.is_none()
                    && (need_usage || need_temp)
                {
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);
                    let repaint = ctx.clone();
                    self.sensor = Some((Instant::now(), rx));
                    std::thread::spawn(move || {
                        let [cpu, gpu] = if need_temp {
                            crate::sensor_sources::temperatures()
                        } else {
                            [None; 2]
                        };
                        let load = if need_usage {
                            crate::sensor_sources::usage()
                        } else {
                            None
                        };
                        if tx.send([load, cpu, gpu]).is_ok() {
                            repaint.request_repaint();
                        }
                    });
                }
                // A previous tick's WMI maximum must not hide a cooler reading.
                let mut pending = self.fallback;
                if s.cpu.is_ok() {
                    pending[1] = None;
                }
                if let Some((when, _)) = &self.sensor
                    && when.elapsed() > interval * 2
                {
                    pending = [None; 3];
                }
                self.metrics.sensors([s.usage, s.cpu.ok(), s.gpu], pending);
            }
            if Instant::now() >= self.sensor_due {
                self.gpu.request();
                self.sensor_due =
                    Instant::now() + Duration::from_secs(if self.settings.slow { 6 } else { 2 });
            }
        }
        if self.page == 9 {
            self.net.poll(
                ctx,
                &self.states[9].input,
                self.settings.slow,
                &mut self.metrics.traffic,
                &mut self.monitor_error,
            );
        }
    }
    fn sidebar(&mut self, ctx: &Context, p: Palette) {
        SidePanel::left("left")
            .exact_width(226.)
            .resizable(false)
            .frame(Frame::new().inner_margin(14).fill(p.panel))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(42., 46.), Sense::hover());
                    let a = r.center();
                    ui.painter().rect_filled(
                        Rect::from_center_size(a, vec2(36., 36.)),
                        10,
                        rgb(0x2264df),
                    );
                    for (x, h) in [(-7., 9.), (0., 16.), (7., 23.)] {
                        ui.painter().rect_filled(
                            Rect::from_min_size(a + vec2(x - 2., 10. - h), vec2(4., h)),
                            2,
                            Color32::WHITE,
                        );
                    }
                    ui.label(bold("WinOpt", 23.));
                    ui.label(RichText::new("RUST").size(11.).color(p.accent));
                });
                ui.add_space(3.);
                let response = ui
                    .horizontal(|ui| {
                        let search = ui.add_sized(
                            [ui.available_width() - 65., 34.],
                            TextEdit::singleline(&mut self.query)
                                .margin(7)
                                .hint_text("Ekran veya ayar"),
                        );
                        if ui
                            .add(
                                Button::new(bold("Ctrl+K", 12.).color(p.muted))
                                    .min_size(vec2(46., 32.)),
                            )
                            .clicked()
                        {
                            search.request_focus();
                        }
                        search
                    })
                    .inner;
                let reveal = ctx.data_mut(|d| {
                    let last = d.get_temp::<usize>(Id::new("active-navigation"));
                    d.insert_temp(Id::new("active-navigation"), self.page);
                    last != Some(self.page)
                });
                if self.pending.is_none()
                    && self.access.is_none()
                    && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K))
                {
                    response.request_focus()
                }
                if ctx.input(|i| i.key_pressed(Key::Escape)) {
                    self.query.clear();
                }
                let q = fold(self.query.trim());
                ui.add_space(4.);
                let mut target = None;
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.;
                    ScrollArea::vertical()
                        .id_salt(("navigation", &q))
                        .auto_shrink([false, false])
                        .max_height((ui.available_height() - 57.).max(160.))
                        .show(ui, |ui| {
                            let fav = self.settings.stars.iter().copied().collect::<Vec<_>>();
                            let mut first = None;
                            for &(name, group) in
                                std::iter::once(&("FAVORİLER", fav.as_slice())).chain(GROUPS.iter())
                            {
                                let mut shown = false;
                                for &i in group {
                                    let page = &PAGES[i];
                                    if !q.is_empty()
                                        && (name == "FAVORİLER"
                                            || !(fold(page.name).contains(&q)
                                                || page
                                                    .actions
                                                    .iter()
                                                    .any(|a| fold(a.0).contains(&q))))
                                    {
                                        continue;
                                    }
                                    if !shown {
                                        ui.add_space(9.);
                                        ui.label(bold(format!("   {name}"), 11.).color(p.muted));
                                        ui.add_space(2.);
                                        shown = true;
                                    }
                                    first.get_or_insert((i, None));
                                    let row = nav(ui, p, ICONS[i], page.name, i == self.page);
                                    if reveal
                                        && i == self.page
                                        && name != "FAVORİLER"
                                        && q.is_empty()
                                    {
                                        row.scroll_to_me(Some(Align::Center));
                                    }
                                    if row.clicked() {
                                        target = Some((i, None));
                                    }
                                }
                            }
                            if !q.is_empty() {
                                for (index, link) in self
                                    .finder
                                    .iter()
                                    .filter(|link| link.key.contains(&q))
                                    .enumerate()
                                {
                                    if index == 0 {
                                        ui.add_space(9.);
                                        ui.label(bold("   AYARLAR", 11.).color(p.muted));
                                    }
                                    let dest = (link.page, Some(link.id.as_str()));
                                    first.get_or_insert(dest);
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), 32.],
                                            Button::new(&link.title).truncate().frame(false),
                                        )
                                        .on_hover_text(format!(
                                            "{}\n{} · {}",
                                            link.title, PAGES[link.page].name, link.id
                                        ))
                                        .clicked()
                                    {
                                        target = Some(dest);
                                    }
                                }
                            }
                            if first.is_none() {
                                ui.label("Ekran veya ayar bulunamadı.");
                            }
                            if response.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                                target = first
                            }
                        });
                });
                ui.separator();
                if nav(ui, p, '', "Ayarlar ve sürüm", self.page == 25).clicked() {
                    target = Some((25, None))
                }
                if let Some((i, id)) = target {
                    if let Some(id) = id {
                        self.states[i].chosen_only = false;
                        self.states[i].pending_only = false;
                        self.states[i].query = id.to_owned();
                    }
                    self.query.clear();
                    self.open(i)
                }
            });
    }
    fn header(&mut self, ui: &mut Ui, p: Palette) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.prev.is_empty(), Button::new(symbol('', 14.)))
                .on_hover_text("Geri")
                .clicked()
                && let Some(i) = self.prev.pop()
            {
                self.next.push(self.page);
                self.change(i)
            }
            if ui
                .add_enabled(!self.next.is_empty(), Button::new(symbol('', 14.)))
                .on_hover_text("İleri")
                .clicked()
                && let Some(i) = self.next.pop()
            {
                self.prev.push(self.page);
                self.change(i)
            }
            let group = GROUPS
                .iter()
                .find(|g| g.1.contains(&self.page))
                .map_or("", |g| g.0);
            ui.label(bold(format!("  {group}    /"), 12.).color(p.muted));
            ui.label(bold(PAGES[self.page].name, 13.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let starred = self.settings.stars.contains(&self.page);
                if ui
                    .button(
                        symbol(if starred { '' } else { '' }, 15.).color(if starred {
                            p.warn
                        } else {
                            p.fg
                        }),
                    )
                    .on_hover_text("Favorilere ekle veya çıkar")
                    .clicked()
                {
                    if !self.settings.stars.remove(&self.page) {
                        self.settings.stars.insert(self.page);
                    }
                    self.save_ui(&ctx);
                }
                if ui
                    .button(symbol(if self.settings.light { '' } else { '' }, 15.))
                    .on_hover_text("Temayı değiştir")
                    .clicked()
                {
                    self.settings.system_theme = false;
                    self.settings.light = !self.settings.light;
                    self.save_ui(&ctx)
                }
                if self.admin {
                    ui.colored_label(p.green, "Yönetici");
                } else if ui
                    .add_enabled(self.task.is_none(), Button::new("Yönetici olarak aç"))
                    .clicked()
                {
                    self.reopen_admin(&ctx);
                }
            });
        });
        ui.add_space(5.);
        ui.separator();
        ui.add_space(5.);
        if !self.notice.is_empty() {
            ui.horizontal(|ui| {
                ui.colored_label(p.warn, &self.notice);
                if ui.small_button("Kapat").clicked() {
                    self.notice.clear();
                }
            });
        }
        if let Some((i, j)) = &self.task {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!(
                    "{}   •   {} sn",
                    PAGES[*i].name,
                    j.start.elapsed().as_secs()
                ));
                if j.queue() {
                    if let Some(n) = j.progress() {
                        ui.add(
                            ProgressBar::new(n as f32 / 100.)
                                .desired_width(80.)
                                .show_percentage(),
                        );
                    }
                    if j.stopping() {
                        ui.label("Geçerli paket bekleniyor…");
                    } else if ui.button("Kuyruğu durdur").clicked() {
                        j.stop();
                    }
                } else if j.write {
                    ui.label("İşlem bitene kadar bekleyin.");
                } else if ui.button("Durdur").clicked() {
                    j.stop();
                }
            });
        }
    }

    fn dashboard(&mut self, ui: &mut Ui, p: Palette) {
        let compact = ui.ctx().content_rect().height() < 700.;
        ui.horizontal(|ui| {
            ui.label(bold("Genel bakış", 24.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if p.button(ui, "Sistem analizi", true).clicked() {
                    self.open(26)
                }
                if compact && ui.link("Canlı izleme").clicked() {
                    self.open(1)
                }
            });
        });
        ui.label(
            RichText::new(format!(
                "{}     •     {}{}",
                self.system.0,
                self.system.1,
                self.overview.cpu_detail()
            ))
            .color(p.muted),
        );
        self.metrics.draw(ui, p);
        if !compact {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Son 60 ölçüm   /   İşlemci, bellek ve GPU kullanımı")
                        .size(13.)
                        .color(p.muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link("Canlı izlemeyi aç  →").clicked() {
                        self.open(1)
                    }
                });
            });
        }
        if let Some(i) = self
            .overview
            .draw(ui, p, self.task.is_some() || self.pending.is_some())
        {
            self.open(i);
        }
        ui.add_space(6.);
        ui.label(bold("Hızlı erişim", 19.));
        ui.horizontal_wrapped(|ui| {
            for i in [30, 17, 18, 15] {
                if ui.link(PAGES[i].name).clicked() {
                    self.open(i);
                }
            }
            if ui
                .add_enabled(self.task.is_none(), Link::new("Bağlantı kalitesi"))
                .clicked()
            {
                self.lab.select_quality();
                self.open(27);
            }
        });
        ui.add_space(3.);
        for pair in [
            [
                (22, "Hazır ayarları incele ve uygula", p.accent),
                (13, "Oturum açılışını düzenle", p.green),
            ],
            [
                (16, "Geçici dosyaları önizle", p.purple),
                (24, "Değişiklik geçmişini incele", p.warn),
            ],
            [
                (27, "Performans ve gecikmeyi ölç", p.green),
                (11, "WinGet ve Windows geçmişini gör", p.accent),
            ],
        ] {
            ui.columns(2, |cols| {
                for (col, (i, sub, c)) in cols.iter_mut().zip(pair) {
                    let (r, resp) =
                        col.allocate_exact_size(vec2(col.available_width(), 78.), Sense::click());
                    let paint = col.painter();
                    paint.rect_filled(r, 12, if resp.hovered() { p.sub } else { p.panel });
                    paint.rect_stroke(
                        r,
                        12,
                        Stroke::new(1_f32, if resp.hovered() { c } else { p.border }),
                        StrokeKind::Inside,
                    );
                    let origin = r.left_center() + vec2(36., 0.);
                    paint.rect_filled(
                        Rect::from_center_size(origin, vec2(40., 40.)),
                        11,
                        c.gamma_multiply(0.13),
                    );
                    paint.text(
                        origin,
                        Align2::CENTER_CENTER,
                        ICONS[i],
                        icon(ICONS[i], 20.),
                        c,
                    );
                    paint.text(
                        origin + vec2(34., -11.),
                        Align2::LEFT_CENTER,
                        PAGES[i].name,
                        FontId::new(16., FontFamily::Name("bold".into())),
                        p.fg,
                    );
                    paint.text(
                        origin + vec2(34., 12.),
                        Align2::LEFT_CENTER,
                        sub,
                        FontId::proportional(13.),
                        p.muted,
                    );
                    paint.text(
                        r.right_center() - vec2(21., 0.),
                        Align2::CENTER_CENTER,
                        "›",
                        FontId::proportional(22.),
                        p.muted,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.open(i)
                    }
                }
            });
        }
        ui.add_space(7.);
        ui.horizontal_wrapped(|ui| {
            for &(label, cmd) in PAGES[0].actions {
                if ui
                    .add_enabled(self.task.is_none(), Button::new(label))
                    .clicked()
                {
                    if cmd == "hardware" {
                        self.open(33);
                    } else if cmd == "health" {
                        self.open(28);
                    } else {
                        self.action(ui.ctx(), label, cmd)
                    }
                }
            }
        });
        if !self.settings.recent.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(p.muted, "Son kullanılanlar");
                for i in self.settings.recent.clone() {
                    if ui.link(PAGES[i].name).clicked() {
                        self.open(i)
                    }
                }
            });
        }
        self.states[0].output(ui, p, 0);
    }
    fn page(&mut self, ui: &mut Ui, p: Palette) {
        let i = self.page;
        let page = &PAGES[i];
        if matches!(i, 22 | 26) {
            use crate::advice_view::Action;
            let busy = self.task.is_some() || self.pending.is_some();
            match self.scans[usize::from(i == 22)].draw(ui, p, busy, i == 22) {
                Some(Action::Page(id)) => self.open(id),
                Some(Action::Inspect(key)) => {
                    self.states[22].load_preset(&key);
                    if i != 22 {
                        self.open(22);
                    }
                }
                Some(Action::Read(args)) => self.start(ui.ctx(), i, args, false),
                Some(Action::Review(args)) => {
                    if let Some(plan) = preview(&args) {
                        self.after = Some(Request {
                            page: i,
                            label: "Seçilen önerileri uygula".into(),
                            args,
                            preview: None,
                        });
                        self.start(ui.ctx(), i, plan, false);
                    }
                }
                None => {}
            }
            if i == 26 {
                return;
            }
        }
        if i == 33 {
            if self.hardware.refresh && self.task.is_none() && self.pending.is_none() {
                self.hardware.refresh = false;
                self.start(ui.ctx(), i, vec!["hardware".into(), "--json".into()], false);
            }
            self.hardware.draw(ui, p, self.task.is_some());
            return;
        }
        if i == 17 {
            use crate::library_view::Action;
            let busy = self.task.is_some() || self.pending.is_some();
            if self.games.refresh && !busy {
                self.games.refresh = false;
                self.start(ui.ctx(), i, self.games.scan(), false);
            }
            match self.games.draw(ui, p, busy || self.task.is_some()) {
                Some(Action::Read(args)) => self.start(ui.ctx(), i, args, false),
                Some(Action::Page(id)) => self.open(id),
                Some(Action::Write(label, args)) => {
                    let request = Request {
                        page: i,
                        label,
                        args,
                        preview: None,
                    };
                    if let Some(dry) = preview(&request.args) {
                        self.after = Some(request);
                        self.start(ui.ctx(), i, dry, false);
                    } else {
                        self.pending = Some(request);
                    }
                }
                None => {}
            }
            self.links(ui, i);
            return;
        }
        if i == 8 {
            use crate::dns_view::Action;
            let busy = self.task.is_some() || self.pending.is_some();
            if self.dns.refresh && !busy {
                self.dns.refresh = false;
                self.start(
                    ui.ctx(),
                    i,
                    vec!["bench".into(), "--history".into(), "--json".into()],
                    false,
                );
            }
            let progress = self
                .task
                .as_ref()
                .filter(|(idx, _)| *idx == 8)
                .and_then(|(_, job)| job.progress());
            match self.dns.draw(
                ui,
                p,
                self.task.is_some() || self.pending.is_some(),
                progress,
            ) {
                Some(Action::Run(args)) => self.start(ui.ctx(), i, args, false),
                Some(Action::Clear) => self.action(
                    ui.ctx(),
                    "DNS geçmişini temizle",
                    "bench --clear-history --yes",
                ),
                Some(Action::Export) => {
                    self.action(ui.ctx(), "DNS geçmişini kaydet", "bench --export @")
                }
                Some(Action::Open(idx)) => self.open(idx),
                Some(Action::Select(requested)) => {
                    if let Some(network) = &self.cats[7]
                        && let Some(id) = dns_suggestion(&requested, network)
                    {
                        let page = &mut self.states[7];
                        if let Some(items) = network["tweaks"].as_array() {
                            for row in items.iter().filter(|v| v["exclusiveGroup"] == "dns") {
                                if let Some(name) = row["id"].as_str() {
                                    page.selected.remove(name);
                                }
                            }
                        }
                        page.selected.insert(id.to_owned());
                        page.pending_only = false;
                        page.query = id.to_owned();
                        page.result = None;
                        self.open(7);
                    } else {
                        self.notice = "Önerilen DNS ağ kataloğunda bulunamadı.".into();
                    }
                }
                None => {}
            }
            return;
        }
        if i == 15 {
            if let Some(job) = self
                .files
                .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                self.task = Some((i, job));
            }
            self.links(ui, i);
            return;
        }
        if i == 16 {
            if let Some(args) =
                self.cleanup
                    .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                if let Some(dry) = preview(&args) {
                    self.after = Some(Request {
                        page: i,
                        label: "Kalıcı silmeyi onayla".into(),
                        args,
                        preview: None,
                    });
                    self.start(ui.ctx(), i, dry, false);
                } else {
                    self.start(ui.ctx(), i, args, false);
                }
            }
            self.links(ui, i);
            return;
        }
        if i == 10 {
            if let Some(args) = self
                .apps
                .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                if let Some(dry) = preview(&args) {
                    self.after = Some(Request {
                        page: i,
                        label: if args[1] == "install" {
                            "Yüklemeyi incele"
                        } else {
                            "Kaldırmayı incele"
                        }
                        .into(),
                        args,
                        preview: None,
                    });
                    self.start(ui.ctx(), i, dry, false);
                } else {
                    self.start(ui.ctx(), i, args, false);
                }
            }
            return;
        }
        if i == 12 {
            if let Some(args) =
                self.debloat
                    .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                if let Some(dry) = preview(&args) {
                    self.after = Some(Request {
                        page: i,
                        label: "Seçilen uygulamaları kaldır".into(),
                        args,
                        preview: None,
                    });
                    self.start(ui.ctx(), i, dry, false);
                } else {
                    self.start(ui.ctx(), i, args, false);
                }
            }
            return;
        }
        if matches!(i, 13 | 14) {
            if let Some(args) = self.launch[i - 13].draw(
                ui,
                p,
                self.task.is_some() || self.pending.is_some(),
                i == 14,
            ) {
                if let Some(dry) = preview(&args) {
                    self.after = Some(Request {
                        page: i,
                        label: "Başlangıç türünü değiştir".into(),
                        args,
                        preview: None,
                    });
                    self.start(ui.ctx(), i, dry, false);
                } else {
                    self.start(ui.ctx(), i, args, false);
                }
            }
            self.links(ui, i);
            return;
        }
        if i == 11 {
            if let Some(args) =
                self.upgrades
                    .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                if let Some(dry) = preview(&args) {
                    self.after = Some(Request {
                        page: i,
                        label: "Seçilen paketleri güncelle".into(),
                        args,
                        preview: None,
                    });
                    self.start(ui.ctx(), i, dry, false);
                } else {
                    self.start(ui.ctx(), i, args, false);
                }
            }
            self.links(ui, i);
            return;
        }
        if i == 32 {
            use crate::transfer_view::Action;
            match self
                .transfer
                .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                Some(Action::Read(args)) => self.start(ui.ctx(), i, args, false),
                Some(Action::Save(args)) => self.start(ui.ctx(), i, args, true),
                Some(Action::Confirm(args, summary)) => {
                    self.pending = Some(Request {
                        page: i,
                        label: "Paketleri kur".into(),
                        args,
                        preview: Some(summary),
                    })
                }
                None => (),
            }
            return;
        }
        if i == 31 {
            if self.programs.refresh && self.task.is_none() && self.pending.is_none() {
                self.programs.start();
                self.start(
                    ui.ctx(),
                    i,
                    vec!["apps".into(), "installed".into(), "--json".into()],
                    false,
                );
            }
            if let Some((id, name)) =
                self.programs
                    .draw(ui, p, self.task.is_some() || self.pending.is_some())
            {
                let req = Request {
                    page: i,
                    label: format!("{name} uygulamasını kaldır"),
                    args: vec!["apps".into(), "remove-installed".into(), id, "--yes".into()],
                    preview: None,
                };
                if let Some(args) = preview(&req.args) {
                    self.after = Some(req);
                    self.start(ui.ctx(), i, args, false);
                }
            }
            self.links(ui, i);
            return;
        }
        if i == 21 {
            if self.security.refresh && self.task.is_none() && self.pending.is_none() {
                self.security.start();
                self.start(ui.ctx(), i, vec!["security".into(), "--json".into()], false);
            }
            self.security.draw(ui, p, self.task.is_some());
            self.links(ui, i);
            return;
        }
        if i == 20 {
            if self.power.refresh && self.task.is_none() && self.pending.is_none() {
                let args = self.power.request();
                self.start(ui.ctx(), i, args, false);
            }
            if self.power.draw(ui, p, self.task.is_some()) {
                self.open(5);
            }
            if self.power.refresh && self.task.is_none() {
                ui.ctx().request_repaint();
            }
            self.links(ui, i);
            return;
        }
        if matches!(i, 29 | 30) {
            use crate::maintenance_view::Action;
            if i == 30 && self.tools.refresh && self.task.is_none() && self.pending.is_none() {
                self.tools.refresh = false;
                let previous = self.states[i].result.take();
                self.start(
                    ui.ctx(),
                    i,
                    vec!["recovery".into(), "points".into(), "--json".into()],
                    false,
                );
                self.states[i].result = previous;
            }
            let action = if i == 29 {
                let active = self
                    .task
                    .as_ref()
                    .filter(|(page, _)| *page == 29)
                    .map(|(_, job)| job);
                self.tools
                    .repair(ui, p, self.admin, self.task.is_some(), active)
            } else {
                self.tools.recovery(ui, p, self.admin, self.task.is_some())
            };
            match action {
                Some(Action::Confirm(label, args, details)) => {
                    self.pending = Some(Request {
                        page: i,
                        label,
                        args,
                        preview: Some(details),
                    })
                }
                Some(Action::Refresh) => {
                    self.tools.refresh = true;
                    ui.ctx().request_repaint();
                }
                Some(Action::Open(dest)) => self.open(dest),
                None => {}
            }
            self.states[i].output(ui, p, i);
            return;
        }
        if i == 23 {
            use crate::backup_view::Action;
            if self.backups.refresh && self.task.is_none() && self.pending.is_none() {
                let args = self.backups.request();
                self.start(ui.ctx(), i, args, false);
            }
            match self.backups.draw(ui, p, self.task.is_some()) {
                Some(Action::Run(args, write)) => self.start(ui.ctx(), i, args, write),
                Some(Action::Review(args, preview)) => {
                    self.pending = Some(Request {
                        page: i,
                        label: "Geri yükle".into(),
                        args,
                        preview: Some(preview),
                    })
                }
                Some(Action::Open(page)) => self.open(page),
                None => {}
            }
            if self.backups.refresh && self.task.is_none() {
                ui.ctx().request_repaint();
            }
            return;
        }
        if i == 24 {
            if self.journals.refresh && self.task.is_none() && self.pending.is_none() {
                let args = self.journals.request();
                self.start(ui.ctx(), i, args, false);
            }
            if let Some(review) = self.journals.draw(ui, p, self.admin, self.task.is_some()) {
                let mut check = review.args.clone();
                check.retain(|s| s != "--yes");
                check.extend(["--dry-run".into(), "--snapshot".into(), "new".into()]);
                self.after = Some(Request {
                    page: i,
                    label: "Kaydı incele".into(),
                    args: review.args,
                    preview: Some(review.preview),
                });
                self.start(ui.ctx(), i, check, false);
            }
            if self.journals.refresh && self.task.is_none() {
                ui.ctx().request_repaint();
            }
            return;
        }
        if i == 19 {
            use crate::driver_view::Action;
            let before = self.settings.auto_drivers;
            let action = self.drivers.draw(
                ui,
                p,
                self.admin,
                self.task.is_some(),
                &mut self.settings.auto_drivers,
            );
            if before != self.settings.auto_drivers {
                self.save_ui(ui.ctx());
                if before {
                    self.driver_scan = false;
                }
            }
            match action {
                Some(Action::Read(flag)) => {
                    let args = self.drivers.read(flag);
                    self.start(ui.ctx(), i, args, false);
                }
                Some(Action::Confirm {
                    label,
                    args,
                    details,
                }) => {
                    self.pending = Some(Request {
                        page: i,
                        label,
                        args,
                        preview: Some(details),
                    })
                }
                None => {}
            }
            if self.task.as_ref().is_some_and(|(page, _)| *page == 19) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("İşlem sürüyor…");
                });
            }
            if self.task.is_none() && (self.driver_scan || self.drivers.refresh) {
                ui.ctx().request_repaint()
            }
            self.links(ui, i);
            return;
        }
        if i == 27 {
            let elapsed = self
                .task
                .as_ref()
                .filter(|(page, _)| *page == i)
                .map(|(_, job)| job.start.elapsed().as_secs());
            if let Some(args) = self.lab.draw(
                ui,
                p,
                self.task.is_some() || self.pending.is_some(),
                elapsed,
            ) {
                self.start(ui.ctx(), i, args, false);
            }
            return;
        }
        if i == 28 {
            if self.health.refresh && self.task.is_none() && self.pending.is_none() {
                let args = self.health.request();
                self.start(ui.ctx(), i, args, false);
            }
            if let Some(dest) = self.health.draw(
                ui,
                p,
                self.task.is_some(),
                self.task.as_ref().is_some_and(|(page, _)| *page == 28),
            ) {
                self.open(dest);
            }
            if self.health.refresh && self.task.is_none() {
                ui.ctx().request_repaint()
            }
            return;
        }
        if i == 0 {
            self.dashboard(ui, p);
            return;
        }
        ui.horizontal(|ui| {
            ui.label(bold(page.name, 24.));
            if matches!(i, 1 | 9) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if p.button(ui, if self.paused { "Devam et" } else { "Duraklat" }, false)
                        .clicked()
                    {
                        self.paused = !self.paused;
                        self.monitor_error.clear();
                        self.net.suspend();
                        self.suspended = true;
                        self.fallback = [None; 3];
                        self.fallback_due = Instant::now();
                        ui.ctx().request_repaint();
                    }
                    if i == 1 {
                        let (label, command) = page.actions[0];
                        if ui
                            .add_enabled_ui(self.task.is_none(), |ui| p.button(ui, label, true))
                            .inner
                            .clicked()
                        {
                            self.action(ui.ctx(), label, command);
                        }
                    }
                });
            }
        });
        if i != 1 {
            ui.colored_label(p.muted, page.hint);
        }
        ui.add_space(5.);
        if i == 1 {
            self.metrics.monitor(
                ui,
                p,
                self.paused,
                self.settings.slow,
                self.sensor.is_some(),
            );
        }
        if i == 9 {
            self.net.controls(ui, p, &mut self.states[i].input);
            let scale = self
                .metrics
                .traffic
                .iter()
                .map(crate::chart::Series::highest)
                .fold(1., f64::max)
                * 1.12;
            let unit = format!("0 – {scale:.2} Mbit/sn").replace('.', ",");
            ui.columns(2, |cols| {
                for (k, (label, c)) in [("İndirme", p.accent), ("Yükleme", p.green)]
                    .iter()
                    .enumerate()
                {
                    self.metrics.traffic[k].tile(&mut cols[k], p, label, &unit, *c, Some(scale))
                }
            });
        }
        if i == 9 {
            self.net.summary(ui, p);
        }
        if !self.monitor_error.is_empty() {
            ui.colored_label(p.warn, &self.monitor_error);
        }
        if i == 25 {
            p.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold(
                    concat!("WinOpt Rust    /    ", env!("CARGO_PKG_VERSION")),
                    17.,
                ));
                let mut mode = if self.settings.system_theme {
                    0
                } else if self.settings.light {
                    1
                } else {
                    2
                };
                let old = mode;
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tema");
                    ui.selectable_value(&mut mode, 0, "Sistem");
                    ui.selectable_value(&mut mode, 1, "Açık");
                    ui.selectable_value(&mut mode, 2, "Koyu");
                });
                let a = old != mode;
                if a {
                    self.settings.system_theme = mode == 0;
                    self.settings.light =
                        mode == 1 || (mode == 0 && ui.ctx().system_theme() == Some(Theme::Light));
                }
                let b = ui
                    .checkbox(
                        &mut self.settings.slow,
                        "Düşük güç modu · ölçüm sıklığını azalt",
                    )
                    .changed();
                let c = ui
                    .add_enabled(
                        !self.admin && cfg!(target_arch = "x86_64"),
                        Checkbox::new(
                            &mut self.settings.auto_update,
                            "Açılışta yeni Rust sürümünü denetle ve ayrı klasöre indir",
                        ),
                    )
                    .changed();
                let d = ui
                    .checkbox(
                        &mut self.settings.auto_drivers,
                        "Sürücüler ekranını açınca Windows Update tekliflerini ara",
                    )
                    .changed();
                let e = ui.button("Son kullanılanları temizle").clicked();
                if e {
                    self.settings.recent.clear()
                }
                if a || b || c || d || e {
                    self.save_ui(ui.ctx())
                }
            });
            use crate::version_view::Action;
            match self.versions.draw(ui, p, self.task.is_some(), self.admin) {
                Some(Action::Check(args)) => self.start(ui.ctx(), i, args, false),
                Some(Action::Confirm {
                    label,
                    args,
                    preview,
                }) => {
                    self.pending = Some(Request {
                        page: i,
                        label,
                        args,
                        preview: Some(preview),
                    })
                }
                Some(Action::Path(label, cmd)) => self.action(ui.ctx(), label, cmd),
                None => {}
            }
            self.links(ui, i);
            return;
        }
        let cat = self.cats[i].is_some();
        if (2..=7).contains(&i) {
            if self.states[i].scan_due
                && self.task.is_none()
                && self.pending.is_none()
                && let Some(catalog) = &self.cats[i]
            {
                self.states[i].scan_due = false;
                self.states[i].audit = None;
                self.states[i].audit_error = None;
                let mut args = vec![
                    "audit".into(),
                    "--catalog".into(),
                    catalog["id"].as_str().unwrap_or_default().to_owned(),
                    "--json".into(),
                ];
                if i == 4
                    && let Some(path) = &self.states[i].game_exe
                {
                    args.extend(["--game-exe".into(), path.clone()]);
                }
                self.task = Some((i, Job::new(ui.ctx(), args, false)));
            }
            ui.horizontal_wrapped(|ui| {
                let mut point = self.admin && !self.states[i].skip_point;
                if ui
                    .add_enabled(
                        self.admin,
                        Checkbox::new(
                            &mut point,
                            if self.admin {
                                "Geri yükleme noktası oluştur"
                            } else {
                                "Geri yükleme noktası (yönetici gerekir)"
                            },
                        ),
                    )
                    .on_disabled_hover_text("Geri yükleme noktası için yönetici izni gerekir.")
                    .changed()
                {
                    self.states[i].skip_point = !point;
                }
                ui.checkbox(
                    &mut self.states[i].restart,
                    "Gerekirse Gezgin’i yeniden başlat",
                );
                if self.states[i].readings.show(ui, p, self.task.is_some()) {
                    self.start(ui.ctx(), i, vec!["measure".into(), "--json".into()], false);
                }
            });
        }
        if matches!(i, 11..=14) && !self.states[i].selected.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    bold(
                        format!("{} öğe seçildi", self.states[i].selected.len()),
                        14.,
                    )
                    .color(p.accent),
                );
                if ui.button("Seçimi temizle").clicked() {
                    self.states[i].selected.clear();
                }
            });
        }
        if i == 22 {
            let ids = self.states[2..=7]
                .iter()
                .flat_map(|s| s.selected.iter().cloned())
                .filter(|id| !id.starts_with("gaming.gpu."))
                .collect();
            self.states[i].profile_toolbar(ui, &ids);
        }
        if i == 18 {
            self.frames.summary(ui, p);
            if ui.available_width() >= 820. {
                ui.columns(2, |col| {
                    p.card().show(&mut col[0], |ui| {
                        ui.label(bold("Canlı ölçüm", 15.).color(p.accent));
                        self.frame_live(ui, p)
                    });
                    p.card().show(&mut col[1], |ui| {
                        ui.label(bold("CSV ve geçmiş", 15.).color(p.accent));
                        self.frame_csv(ui, p)
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.frames.history_tab, false, "Canlı ölçüm");
                    ui.selectable_value(&mut self.frames.history_tab, true, "CSV ve geçmiş");
                });
                if self.frames.history_tab {
                    self.frame_csv(ui, p);
                } else {
                    self.frame_live(ui, p);
                }
            }
        }
        if !cat && !matches!(i, 9 | 18) {
            self.states[i].options(ui, i, p);
        }
        if matches!(i, 4 | 17 | 18 | 7..=9) {
            let mut target = None;
            ui.horizontal_wrapped(|ui| {
                if i == 4
                    && let Some(cat) = &mut self.cats[i]
                {
                    ui.add_enabled_ui(self.task.is_none(), |ui| {
                        let selected = self.states[i].game_exe.is_some();
                        if ui
                            .button(if selected {
                                "Oyunu değiştir"
                            } else {
                                "Oyun seç (.exe)"
                            })
                            .clicked()
                            && let Some(path) = crate::panels::pick_exe()
                        {
                            self.states[i].select_game(cat, Some(path));
                            ui.ctx().request_repaint();
                        }
                        if selected
                            && ui
                                .button("EXE seçimini temizle")
                                .on_hover_text("Yalnızca bu ekrandaki dosya seçimini temizler")
                                .clicked()
                        {
                            self.states[i].select_game(cat, None);
                            ui.ctx().request_repaint();
                        }
                    });
                }
                for idx in if matches!(i, 7..=9) {
                    [7, 8, 9]
                } else {
                    [4, 17, 18]
                } {
                    if idx != i && ui.link(PAGES[idx].name).clicked() {
                        target = Some(idx);
                    }
                }
                if i == 18 {
                    ui.separator();
                    ui.colored_label(p.muted, "Windows");
                }
                self.inline_links(ui, i);
            });
            if let Some(idx) = target {
                self.change(idx);
                return;
            }
        }
        let mut action = None;
        if !matches!(i, 1 | 18) {
            ui.add_enabled_ui(self.task.is_none(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for &(label, t) in page.actions {
                        if (2..=7).contains(&i) && t.starts_with("apply ") && t.contains("--yes") {
                            continue;
                        }
                        if cat && (t.starts_with("list ") || t == "apps presets") {
                            continue;
                        }
                        let primary = if cat {
                            (label == "Önizle" && !(2..=7).contains(&i)) || label == "Yükle"
                        } else {
                            t == page.actions[0].1
                        };
                        let enabled = !(2..=7).contains(&i)
                            || !t.starts_with("apply ")
                            || (self.states[i].audit.is_some()
                                && !self.states[i].selected.is_empty());
                        if ui
                            .add_enabled_ui(enabled, |ui| p.button(ui, label, primary))
                            .inner
                            .on_hover_text(format!("winopt {t}"))
                            .clicked()
                        {
                            action = Some((label, t));
                        }
                    }
                    if i == 9 {
                        let snapshot = self.net.snapshot(&self.states[i].input);
                        if ui
                            .add_enabled(snapshot.is_some(), Button::new("JSON kaydet"))
                            .on_hover_text(
                                "Görünen bağdaştırıcının IP, ağ geçidi ve DNS adreslerini içerir.",
                            )
                            .clicked()
                            && let Some(snapshot) = snapshot
                            && let Some(path) = crate::panels::save_path("json")
                        {
                            match serde_json::to_string_pretty(&snapshot) {
                                Ok(body) => {
                                    self.states[i].result = None;
                                    self.task = Some((i, Job::save_network(ui.ctx(), path, body)));
                                }
                                Err(e) => self.states[i].result = Some(Err(e.to_string())),
                            }
                        }
                    }
                });
            });
        }
        if let Some((label, t)) = action {
            self.action(ui.ctx(), label, t)
        }
        if !matches!(i, 2..=9 | 17 | 18) {
            self.links(ui, i);
        }
        if i == 18
            && let Some((path, body)) = self.frames.draw(ui, p, self.task.is_none())
        {
            self.task = Some((i, Job::save_text(ui.ctx(), path, body)));
        }
        ui.add_space(4.);
        if self.states[i].result.is_some() {
            if ui.small_button("Sonucu kapat").clicked() {
                self.states[i].result = None
            }
            self.states[i].output(ui, p, i);
        }
        if let Some(cat) = &self.cats[i] {
            self.states[i].catalog(ui, p, cat, i);
        }
    }
    fn frame_live(&mut self, ui: &mut Ui, p: Palette) {
        let i = 18;

        if let Some((label, args)) = ui
            .add_enabled_ui(self.task.is_none(), |ui| self.frames.picker(ui, p))
            .inner
        {
            self.pending = Some(Request {
                page: i,
                label,
                args,
                preview: None,
            });
        }
        if let Some(args) = ui
            .add_enabled_ui(self.task.is_none(), |ui| self.frames.session(ui, p))
            .inner
        {
            let label = if args[1] == "--stop" {
                "İzlemeyi durdur"
            } else {
                "Tek oturumluk oyun profili"
            };
            self.dispatch(ui.ctx(), i, label, "games", args);
        }
    }
    fn frame_csv(&mut self, ui: &mut Ui, p: Palette) {
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            self.states[18].options(ui, 18, p);
            ui.horizontal_wrapped(|ui| {
                for &(label, t) in PAGES[18].actions {
                    if p.button(ui, label, label == "CSV incele").clicked() {
                        self.action(ui.ctx(), label, t);
                    }
                }
            });
        });
    }
    fn links(&mut self, ui: &mut Ui, i: usize) {
        ui.horizontal_wrapped(|ui| self.inline_links(ui, i));
    }
    fn inline_links(&mut self, ui: &mut Ui, i: usize) {
        let links: &[(&str, &str)] = match i {
            4 | 17 | 18 => &[
                ("Grafik tercihleri", "ms-settings:display-advancedgraphics"),
                ("Game Bar", "ms-settings:gaming-gamebar"),
                ("Yakalamalar", "ms-settings:gaming-gamedvr"),
            ],
            7 | 9 => &[("Windows ağ ayarları", "ms-settings:network")],
            11 | 19 => &[
                ("Windows Update", "ms-settings:windowsupdate"),
                (
                    "İsteğe bağlı güncellemeler",
                    "ms-settings:windowsupdate-optionalupdates",
                ),
            ],
            13 => &[("Windows başlangıç ayarları", "ms-settings:startupapps")],
            15 | 16 => &[("Windows depolama ayarları", "ms-settings:storagesense")],
            20 => &[("Pil ve güç ayarları", "ms-settings:powersleep")],
            21 => &[("Windows Güvenliği", "windowsdefender:")],
            25 => &[(
                "GitHub sürümleri",
                "https://github.com/Shidori5417/WinOpt/releases",
            )],
            31 => &[("Windows yüklü uygulamalar", "ms-settings:appsfeatures")],
            _ => &[],
        };
        for (label, url) in links {
            if ui.link(*label).clicked() {
                let url = url.encode_utf16().chain([0]).collect::<Vec<_>>();
                if unsafe {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        windows_sys::w!("open"),
                        url.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        1,
                    ) as usize
                } <= 32
                {
                    self.notice = "Windows bu bağlantıyı açamadı.".into();
                }
            }
        }
    }
    fn access_dialog(&mut self, ctx: &Context, p: Palette) {
        let Some(choice) = &self.access else { return };
        let mut admin = false;
        let mut local = false;
        let mut cancel = false;
        let modal=Modal::new(Id::new("catalog-access")).show(ctx,|ui|{
            ui.set_width(510.);
            ui.label(bold("Yönetici izni gerekiyor",21.));
            ui.label("Aşağıdaki ayarlar sistem genelinde değişiklik yapar. Yönetici olarak açarsanız seçimler yeniden denetlenir.");
            ScrollArea::vertical().max_height(215.).show(ui,|ui|{
                for title in &choice.restricted {ui.colored_label(p.warn,format!("• {title}"));}
            });
            if !choice.local.is_empty() {
                ui.label(format!("Bu oturumda {} ayarı ayrı önizleyebilirsiniz. Diğerleri seçili kalır.",choice.local.len()));
            }
            ui.separator();
            ui.horizontal_wrapped(|ui|{
                cancel=p.button(ui,"Vazgeç",false).clicked();
                if !choice.local.is_empty() {
                    local=p.button(ui,"Diğerlerini önizle",false).clicked();
                }
                admin=p.button(ui,"Yönetici olarak aç",true).clicked();
            });
        });
        if admin || local || cancel || modal.should_close() {
            let Some(choice) = self.access.take() else {
                return;
            };
            let i = choice.page;
            if self.task.is_some() || self.page != i {
                return;
            }
            if admin {
                self.reopen_admin(ctx)
            } else if local {
                let template = PAGES[i].actions[3].1;
                match self.states[i].command_with_ids(i, template, choice.local) {
                    Ok(args) => {
                        self.dispatch(ctx, i, "Kullanıcı ayarlarını uygula", template, args)
                    }
                    Err(e) => self.states[i].result = Some(Err(e)),
                }
            }
        }
    }
    fn confirm(&mut self, ctx: &Context, p: Palette) {
        if self.access.is_some() {
            self.access_dialog(ctx, p);
            return;
        }
        let Some(r) = &self.pending else { return };
        let mut approve = false;
        let mut cancel = false;
        let catalog = (2..=7).contains(&r.page) && r.args.first().is_some_and(|s| s == "apply");
        let titles: Vec<_> = r
            .preview
            .iter()
            .flat_map(|s| s.lines())
            .filter_map(|s| s.strip_prefix("Planlanan ayar • "))
            .collect();
        let approve_label = if catalog && !titles.is_empty() {
            format!("{} ayarı uygula", titles.len())
        } else if r.page == 16 {
            "Kalıcı olarak sil".into()
        } else if r.page == 24 {
            "Değişiklikleri geri al".into()
        } else {
            r.label.clone()
        };
        let modal=Modal::new(Id::new("review")).show(ctx,|ui|{
        ui.set_width(510.);ui.label(bold(format!("{}  /  {}",PAGES[r.page].name,r.label),21.));
        ui.colored_label(p.warn,match r.page{
 2..=7 if catalog=>"Değişen değerler geri alma kaydına yazılır. Hedefler değişirse işlem durur.",
 26=>"Yalnızca seçtiğiniz ayarlar uygulanır. Önizlemeden sonra durum değişirse işlem durur.",
 8=>"Kaydedilen tüm DNS ölçümleri kalıcı olarak silinecek.",
            16=>"Dosyalar Geri Dönüşüm Kutusu’na taşınmadan kalıcı olarak silinir. Çökme dökümleri tanı için gerekebilir. DirectX önbelleği yeniden oluşturulurken oyunlar kısa süreli takılabilir.",
            12|31=>"Kaldırılan öğeler WinOpt üzerinden geri yüklenemez.",
            10|11|32 if matches!(r.args[1].as_str(),"install"|"upgrade"|"import")=>"WinGet kaynak ve paket lisansları kabul edilir. Windows yönetici izni isteyebilir.",
            17 if r.args[1]=="--save"=>"Profil kaydedilecek. İzleme başlatılana kadar sistem ayarları değişmez.",
            17 if r.args[1]=="--forget"=>"Yalnızca kayıtlı profil silinecek. Oyun dosyaları korunur.",
            17 if r.args[1]=="--watch"=>"İzleme arka planda sürer. Oyun başladığında profil uygulanır ve oyun kapandığında değişiklikler geri alınır.",
            18 if r.args[1]=="--watch-once"=>"Oyunu kendiniz açın. İlk eşleşen oturum için ayarlar uygulanır. Oyun kapanınca veya izleme durdurulunca WinOpt geri almayı dener.",
            18 if r.args[1]=="--stop"=>"Etkin oyun izlemesi durdurulur. WinOpt oturum değişikliklerini geri almayı dener.",
            18=>"İlk ölçümde PresentMon GitHub’dan indirilir ve SHA-256 ile doğrulanır. Performans günlüğü veya yönetici izni gerekebilir.",
            19 if r.args[1]=="--install"=>"Mevcut sürücü değişebilir. Devam etmeden önce yedek almanız önerilir.",
            29 if r.args.iter().any(|v|v=="--yes")=>"Windows dosyaları değişebilir. İnternet bağlantısı ve yeniden başlatma gerekebilir.",
            25 if r.args[1]=="update-open"=>"Doğrulanan sürüm ayrı pencerede açılacak. Komut kaydınız değişmez.",
            25 if r.args[1]=="update-install"=>"Seçilen Rust sürümü ayrı bir klasörde hazırlanacak.",
            _=>"Devam etmeden önce işlemi ve hedefleri inceleyin."
        });
        if let Some(warning)=r.preview.as_deref().and_then(|s|s.lines().find(|line|line.starts_with(crate::tweak_report::ADAPTER_WARNING))){
            ui.label(bold(warning,15.).color(p.warn));
        }
        ScrollArea::vertical().max_height(290.).show(ui,|ui|{
            if r.page==18 && r.args[1]=="--watch-once" {
                ui.label(&r.args[2]);
            }
            if catalog {
                for title in &titles {ui.label(bold(format!("• {title}"),15.));}
                if let Some(s)=&r.preview {
                    for line in ["Etkinleşmesi için bilgisayarı yeniden başlatın.","Etkinleşmesi için oturumu kapatıp açın.","Gezgin’in yeniden başlaması veya oturumun yenilenmesi gerekir."] {
                        if s.lines().any(|l|l==line){ui.colored_label(p.warn,line);}
                    }

                }
            }
            if !matches!(r.page,16|18){
                let shown=r.args.iter().take_while(|v|!matches!(v.as_str(),"--expected"|"--snapshot")).map(|v|if v.contains(' '){format!("\"{v}\"")}else{v.clone()}).collect::<Vec<_>>().join(" ");
                ui.collapsing("Komut ayrıntıları",|ui|{ui.monospace(format!("winopt {shown}"));});
            }
            if let Some(s)=&r.preview{
                ui.separator();
                if catalog {
                    for line in s.lines().filter(|l|!l.starts_with("Planlanan ayar • ")&&!l.starts_with("Etkinleşmesi için ")&&!l.starts_with("Gezgin’in yeniden")&&!l.starts_with("DEĞİŞECEK ")) {
                        if !line.is_empty(){ui.label(line);}
                    }
                    ui.collapsing("Teknik değişiklikler",|ui|{for line in s.lines().filter(|l|l.starts_with("DEĞİŞECEK ")){ui.label(line);}});
                } else {ui.label(s);}
            }
        });
        ui.separator();
        ui.horizontal(|ui|{
            cancel=p.button(ui,"Vazgeç",false).clicked();
            approve=p.button(ui,&approve_label,true).clicked();
        });
    });
        if approve && let Some(r) = self.pending.take() {
            self.start(ctx, r.page, r.args, true)
        } else if cancel || modal.should_close() {
            self.pending = None;
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.settings.system_theme
            && !cfg!(feature = "image")
            && let Some(theme) = ctx.system_theme()
            && self.settings.light != (theme == Theme::Light)
        {
            self.settings.light = theme == Theme::Light;
            Palette::get(self.settings.light).apply(ctx, self.settings.light);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.task.as_ref().is_some_and(|(_, j)| j.write)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice = "İşlem sürüyor. Tamamlandıktan sonra kapatabilirsiniz.".into();
        }
        #[cfg(feature = "image")]
        if let Some((page, light)) = crate::visual_test::step(
            ctx,
            self.files.ready(),
            self.overview.ready(),
            self.states[self.page].audit.as_ref().map(|_| self.page),
        ) {
            if page == 2
                && self.page == 2
                && std::env::var_os("WINOPT_TEST_REDESIGN").is_some()
                && let Some(rows) = &self.states[page].audit
            {
                self.states[page].selected = rows
                    .iter()
                    .filter(|(_, r)| r.pending())
                    .take(2)
                    .map(|(id, _)| id.clone())
                    .collect();
            }
            if page == 6
                && self.page == page
                && self.access.is_none()
                && std::env::var_os("WINOPT_TEST_ACCESS").is_some()
                && let Some(rows) = &self.states[page].audit
                && let Some(cat) = &self.cats[page]
            {
                let ids = rows
                    .iter()
                    .filter(|(_, row)| row.pending())
                    .map(|(id, _)| id.clone())
                    .collect();
                self.states[page].selected = ids;
                self.access = Choice::from_selection(page, cat, &self.states[page]).ok();
            }
            if self.page != page {
                self.change(page);
                if page == 11 && std::env::var_os("WINOPT_TEST_APP_HISTORY").is_some() {
                    self.upgrades.history_sample();
                }
                #[cfg(feature = "image")]
                if page == 4
                    && std::env::var_os("WINOPT_TEST_GAME_EXE").is_some()
                    && let Some(cat) = &mut self.cats[4]
                    && let Ok(path) = std::env::current_exe()
                {
                    self.states[4].select_game(cat, Some(path.to_string_lossy().into_owned()));
                }
                if page == 26 && std::env::var_os("WINOPT_TEST_ADVICE").is_some() {
                    self.start(
                        ctx,
                        26,
                        vec!["analysis".into(), "auto".into(), "--json".into()],
                        false,
                    );
                }
                #[cfg(feature = "image")]
                if page == 17 && std::env::var_os("WINOPT_TEST_LIBRARY").is_some() {
                    self.games.refresh = false;
                    self.games.sample();
                }
                #[cfg(feature = "image")]
                if page == 25 && std::env::var_os("WINOPT_TEST_VERSION").is_some() {
                    self.versions.sample();
                }
                if page == 8
                    && let Ok(kind) = std::env::var("WINOPT_TEST_DNS")
                {
                    self.dns.example(kind == "history");
                }
                if page == 27 && std::env::var_os("WINOPT_TEST_LAB").is_some() {
                    self.lab.receive(Ok(r#"[{"Time":"2026-12-14T15:08:12","Cpu":24,"Range":4,"Ram":8.37,"Total":16,"Free":145},{"Time":"2026-12-14T14:56:02","Cpu":37,"Range":6,"Ram":9.64,"Total":16,"Free":136},{"Time":"2026-12-14T13:02:05","Cpu":49,"Range":9,"Ram":10.7,"Total":16,"Free":132}]"#.into()));
                }
                if page == 15
                    && let Ok(root) = std::env::var("WINOPT_TEST_FILES")
                {
                    self.files.path = root.clone();
                    self.start(
                        ctx,
                        15,
                        vec![
                            "storage".into(),
                            if std::env::var_os("WINOPT_TEST_COPIES").is_some() {
                                "--duplicates"
                            } else {
                                "--large"
                            }
                            .into(),
                            root,
                            "--json".into(),
                        ],
                        false,
                    );
                }
                if page == 22 {
                    self.states[22].load_preset("oyun");
                }
                if page == 18 {
                    let _ = self.frames.load(&crate::visual_test::frame_data());
                }
            }
            if light != self.settings.light {
                self.settings.light = light;
                Palette::get(light).apply(ctx, light);
            }
        }
        self.poll(ctx);
        let p = Palette::get(self.settings.light);
        self.sidebar(ctx, p);
        if self.pending.is_none()
            && self.access.is_none()
            && let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            if self.page == 4 {
                if self.task.is_none()
                    && let Some(cat) = &mut self.cats[4]
                {
                    if path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                        && let Some(exe) = path.to_str()
                    {
                        self.states[4].select_game(cat, Some(exe.into()));
                    } else {
                        self.notice = "Oyunun .exe dosyasını bırakın.".into();
                    }
                }
            } else if self.page == 15 {
                if self.task.is_none() {
                    self.files.drop_path(&path);
                }
            } else {
                self.states[self.page].input = path.to_string_lossy().into_owned();
            }
        }
        let i = self.page;
        if (2..=7).contains(&i)
            && !self.states[i].selected.is_empty()
            && let Some(cat) = &self.cats[i]
        {
            let review = TopBottomPanel::bottom("selection")
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(p.panel)
                        .inner_margin(Margin::symmetric(18, 10))
                        .stroke(Stroke::new(1_f32, p.border)),
                )
                .show(ctx, |ui| {
                    self.states[i].selection_bar(ui, p, cat, self.task.is_some())
                })
                .inner;
            let keyboard = self.task.is_none()
                && self.pending.is_none()
                && self.access.is_none()
                && self.states[i].audit.is_some()
                && ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Enter));
            if (review || keyboard)
                && let Some(&(label, command)) = PAGES[i]
                    .actions
                    .iter()
                    .find(|(_, t)| t.starts_with("apply ") && t.contains("--yes"))
            {
                self.action(ctx, label, command);
            }
        }
        if (2..=7).contains(&i)
            && let Some(Ok(text)) = &self.states[i].result
            && let Some(path) = text
                .lines()
                .find_map(|line| line.strip_prefix("Geri alma kaydı: "))
                .map(str::to_owned)
        {
            let clicked = TopBottomPanel::bottom("undo-link")
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(p.green, "Ayarlar uygulandı");
                        ui.add_enabled(self.task.is_none(), Button::new("Geri alma kaydını incele"))
                            .clicked()
                    })
                    .inner
                })
                .inner;
            if clicked {
                self.journals.load(Some(path));
                self.open(24);
            }
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                self.header(ui, p);
                ScrollArea::vertical()
                    .id_salt(("screen", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.page(ui, p)
                    });
            });
        self.confirm(ctx, p);
    }
}
pub fn run(resume: Option<String>) {
    let mut viewport = ViewportBuilder::default()
        .with_inner_size([1180., 800.])
        .with_min_inner_size([960., 610.])
        .with_app_id("WinOpt.Rust");
    #[cfg(feature = "image")]
    if std::env::var_os("WINOPT_VISUAL_TEST").is_some()
        && std::env::var_os("WINOPT_TEST_HEALTH_COMPACT").is_some()
    {
        viewport = viewport.with_inner_size([960., 610.]);
    }
    #[cfg(feature = "image")]
    if std::env::var_os("WINOPT_VISUAL_TEST").is_some()
        && let Ok(scale) = std::env::var("WINOPT_TEST_SCALE")
    {
        let factor = match scale.as_str() {
            "125" => 1.25,
            "150" => 1.5,
            _ => 1.,
        };
        let size = if std::env::var_os("WINOPT_TEST_HEALTH_COMPACT").is_some() {
            vec2(960., 610.)
        } else {
            vec2(1180., 800.)
        };
        viewport = viewport.with_inner_size(size * factor);
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/WinOpt.png")) {
        viewport = viewport.with_icon(icon)
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "WinOpt",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, resume)))),
    ) {
        let msg=format!("Arayüz başlatılamadı. Grafik sürücüsünü kontrol edin. Komut satırı için winopt-cli.exe kullanılabilir.\n{e}\0").encode_utf16().collect::<Vec<_>>();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                msg.as_ptr(),
                windows_sys::w!("WinOpt"),
                16,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_migration_keeps_explicit_rust_preferences() {
        assert!(initial_theme("\u{feff}Light\r\n").light);
        assert!(initial_theme("Default").system_theme);
        assert!(!initial_theme("Dark").light);
        let old: Settings = serde_json::from_str(r#"{"light":true}"#).unwrap();
        assert!(old.light && !old.system_theme);
    }
    #[test]
    fn finder_indexes_each_setting_once_in_its_own_catalog() {
        let cats = catalogs();
        let links = tweak_links(&cats);
        assert_eq!(
            links.len(),
            cats[22].as_ref().unwrap()["tweaks"]
                .as_array()
                .unwrap()
                .len()
        );
        let unique: BTreeSet<_> = links.iter().map(|l| &l.id).collect();
        assert_eq!(unique.len(), links.len());
        let hit = links
            .iter()
            .find(|l| l.key.contains(&fold("TELEMETRİ VE GERİ")))
            .unwrap();
        assert_eq!(hit.page, 2);
        assert!(hit.key.contains(&fold("TELEMETRY.TASKS.OFF")));
    }
    #[test]
    fn routes() {
        let mut all = GROUPS
            .iter()
            .flat_map(|g| g.1.iter().copied())
            .collect::<Vec<_>>();
        all.sort();
        assert_eq!(all, (0..PAGES.len()).collect::<Vec<_>>());
        assert_eq!(ICONS.len(), PAGES.len());
    }
    #[test]
    fn dns_selection_is_scoped_to_network_providers() {
        let network =
            serde_json::json!({"tweaks":[{"id":"dns.x","exclusiveGroup":"dns"},{"id":"other"}]});
        assert_eq!(dns_suggestion("dns.x", &network), Some("dns.x"));
        assert_eq!(dns_suggestion("other", &network), None);
        assert_eq!(
            dns_suggestion("VPN bağlı. Öneri sunulmadı.", &network),
            None
        );
    }
    #[test]
    fn custom_profile_roundtrip_uses_selected_ids() {
        let cats = catalogs();
        let items = cats[22].as_ref().unwrap()["tweaks"].as_array().unwrap();
        assert_eq!(items.len(), 106);
        for preset in crate::presets::PRESETS {
            let mut s = State::new(22);
            s.load_preset(preset.key);
            assert!(
                s.selected
                    .iter()
                    .all(|id| items.iter().any(|t| t["id"] == *id))
            );
            s.input = "custom.json".into();
            let args = s.command(22, "profiles export @").unwrap();
            assert_eq!(args[3], "--only");
            let a = s.command(22, "profiles apply --only @ --yes").unwrap();
            assert_eq!(
                preview(&a).unwrap(),
                [
                    "profiles",
                    "review",
                    "--only",
                    &args[4],
                    "--snapshot",
                    "new"
                ]
            );
        }
        assert!(
            State::new(22)
                .command(22, "profiles preview --only @")
                .is_err()
        );
    }
    #[test]
    fn upgrade_scans_do_not_start_confirmation() {
        for command in [
            "apps upgrade --json",
            "apps history",
            "apps history --json",
            "apps upgrade --json --include-unknown",
        ] {
            assert!(preview(&crate::pages::arguments(command, "").unwrap()).is_none());
        }
        let args =
            crate::pages::arguments("apps upgrade winget:Test.App --include-unknown --yes", "")
                .unwrap();
        assert_eq!(
            preview(&args).unwrap(),
            [
                "apps",
                "upgrade",
                "winget:Test.App",
                "--include-unknown",
                "--dry-run",
                "--snapshot",
                "new"
            ]
        );
    }
    #[test]
    fn exact_preview() {
        let a = crate::pages::arguments("apply --catalog gaming --only @ --yes", "a,b").unwrap();
        assert_eq!(
            preview(&a).unwrap(),
            [
                "apply",
                "--catalog",
                "gaming",
                "--only",
                "a,b",
                "--dry-run",
                "--snapshot",
                "new"
            ]
        );
    }
    #[test]
    fn catalogs_load() {
        for i in [2, 3, 4, 5, 6, 7] {
            assert!(catalog(i).is_some());
        }
    }
    #[test]
    fn one_time_watch_previews_the_selected_preset_without_saving_it() {
        for (key, preset) in [("gaming", "oyun"), ("competitive", "rekabetci")] {
            let args = ["games", "--watch-once", "example.exe", key, "--yes"].map(String::from);
            assert_eq!(preview(&args).unwrap(), ["profiles", "preview", preset]);
        }
    }
    #[test]
    fn preview_never_confirms_a_write() {
        for (i, page) in PAGES.iter().enumerate() {
            for (_, t) in page.actions {
                if !t.contains("--yes") {
                    continue;
                }
                let args = crate::pages::arguments(t, "sample").unwrap();
                if let Some(dry) = preview(&args) {
                    assert!(!dry.iter().any(|v| v == "--yes"));
                    if matches!(i, 12..=14 | 16) {
                        assert!(dry.ends_with(&["--snapshot".into(), "new".into()]));
                    }
                }
            }
        }
    }
}
