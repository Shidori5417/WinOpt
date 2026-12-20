use crate::{
    catalog_session::{self, Choice},
    chart::Metrics,
    jobs::Job,
    pages::PAGES,
    panels::{State, catalog, fold},
    theme::*,
};
use egui::*;
mod caption;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    hash::Hash,
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
    UI::{
        Shell::{IsUserAnAdmin, ShellExecuteW},
        WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW},
    },
};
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
    collapsed: BTreeSet<String>,
    slow: bool,
}
fn prefs() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"WinOpt\Rust\ui.json"))
}
impl Settings {
    fn reveal_page(&mut self, page: usize) {
        if page > 1
            && page != 25
            && let Some((group, _)) = GROUPS.iter().find(|(_, pages)| pages.contains(&page))
        {
            self.collapsed.remove(*group);
        }
    }
    fn appearance(&self, system_light: Option<bool>) -> (bool, bool) {
        let light = if self.system_theme {
            system_light.unwrap_or(self.light)
        } else {
            self.light
        };
        (light, self.slow)
    }
}
fn group_heading(
    ui: &mut Ui,
    p: Palette,
    name: &str,
    collapsed: bool,
    searching: bool,
    time: f32,
) -> bool {
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), if searching { 20. } else { 30. }),
        if searching {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let id = ui.make_persistent_id(("navigation-group", name));
    let active = !searching && (r.hovered() || r.has_focus());
    if active {
        ui.painter().rect_filled(rect, 6., p.sub);
    }
    if r.has_focus() {
        ui.painter()
            .rect_stroke(rect, 6., Stroke::new(1.5_f32, p.accent), StrokeKind::Inside);
    }
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    let ink = if active { p.fg } else { p.muted };
    ui.painter().text(
        pos2(rect.left() + 9., rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::new(11., FontFamily::Name("bold".into())),
        ink,
    );
    if searching {
        return false;
    }
    r.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            true,
            format!("{name} grubunu {}", if collapsed { "aç" } else { "daralt" }),
        )
    });
    let t = anim_factor(ui.ctx(), id, !collapsed, time);
    let axis = Vec2::angled(t * std::f32::consts::FRAC_PI_2);
    let center = pos2(rect.right() - 15., rect.center().y);
    let side = axis.rot90() * 4.;
    ui.painter().line(
        vec![
            center - axis * 2. - side,
            center + axis * 2.,
            center - axis * 2. + side,
        ],
        Stroke::new(1.5_f32, ink),
    );
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

const SESSION_LOG_LIMIT: usize = 32 * 1024;
const SESSION_LOG_TRIM_TARGET: usize = 16 * 1024;
const SESSION_FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const SESSION_FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
static SESSION_LOG_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionEvent {
    Startup,
    AppInit,
    RunError,
    PageChange,
    CloseRequested,
    CloseBlocked,
    ElevateClose,
    OnExit,
    AnalysisStart(u64),
    AnalysisCancel(u64),
    AnalysisReceived(u64),
    AnalysisFailed(u64),
}

impl SessionEvent {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Startup => "startup",
            Self::AppInit => "app_init",
            Self::RunError => "run_error",
            Self::PageChange => "page_change",
            Self::CloseRequested => "close_requested",
            Self::CloseBlocked => "close_blocked",
            Self::ElevateClose => "elevate_close",
            Self::OnExit => "on_exit",
            Self::AnalysisStart(_) => "analysis_start",
            Self::AnalysisCancel(_) => "analysis_cancel",
            Self::AnalysisReceived(_) => "analysis_received",
            Self::AnalysisFailed(_) => "analysis_failed",
        }
    }
}

fn is_visual_test_run() -> bool {
    #[cfg(feature = "image")]
    {
        std::env::var_os("WINOPT_VISUAL_TEST").is_some()
    }
    #[cfg(not(feature = "image"))]
    {
        false
    }
}

fn is_safe_session_base(base: &Path) -> bool {
    let mut parts = base.components();
    matches!(
        parts.next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    ) && parts.next() == Some(Component::RootDir)
        && !parts.any(|c| matches!(c, Component::ParentDir))
        && std::fs::symlink_metadata(base).is_ok_and(|m| {
            m.is_dir() && m.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT == 0
        })
}

fn pending_game_session(base: &Path) -> bool {
    let root = base.join("WinOpt");
    let dir = root.join("game-sessions");
    if ![base, root.as_path(), dir.as_path()]
        .into_iter()
        .all(is_safe_session_base)
    {
        return false;
    }
    let path = root.join("game-watch.lock");
    let _guard = match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && m.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT == 0 => {
            let Ok(file) = std::fs::File::open(path) else {
                return false;
            };
            if file.try_lock_shared().is_err() {
                return false;
            }
            Some(file)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        _ => return false,
    };
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.take(128).flatten().any(|e| {
            e.path().extension().is_some_and(|ext| ext == "json")
                && e.metadata().is_ok_and(|m| {
                    m.is_file() && m.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT == 0
                })
        })
    })
}
#[test]
fn game_recovery_hint_ignores_active_watchers_and_never_opens_journals() {
    let base = std::env::temp_dir().join(format!("winopt-session-hint-{}", std::process::id()));
    let root = base.join("WinOpt");
    let dir = root.join("game-sessions");
    std::fs::create_dir(&base).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    assert!(!pending_game_session(&base));
    let journal = dir.join("session.json");
    std::fs::write(&journal, b"sample").unwrap();
    assert!(pending_game_session(&base));
    let lock = std::fs::File::create_new(root.join("game-watch.lock")).unwrap();
    lock.try_lock().unwrap();
    assert!(!pending_game_session(&base));
    drop(lock);
    assert!(pending_game_session(&base));
    assert_eq!(std::fs::read(journal).unwrap(), b"sample");
    std::fs::remove_dir_all(base).unwrap();
}
fn ensure_safe_session_dir(path: &Path) -> std::io::Result<()> {
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe session log directory",
        ));
    }
    Ok(())
}

fn format_session_line(page: usize, event: SessionEvent) -> String {
    let suffix = match event {
        SessionEvent::AnalysisStart(id)
        | SessionEvent::AnalysisCancel(id)
        | SessionEvent::AnalysisReceived(id)
        | SessionEvent::AnalysisFailed(id) => format!(" run={id}"),
        _ => String::new(),
    };
    format!(
        "time={} pid={} page={page} event={}{suffix}\n",
        chrono::Local::now().to_rfc3339(),
        std::process::id(),
        event.as_str(),
    )
}

fn write_session_line_to(base: &Path, line: &str) -> std::io::Result<()> {
    if line.len() > SESSION_LOG_LIMIT {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Session log line exceeds limit",
        ));
    }
    if !is_safe_session_base(base) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Unsafe base directory",
        ));
    }
    let _guard = SESSION_LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let winopt_dir = base.join("WinOpt");
    ensure_safe_session_dir(&winopt_dir)?;
    let rust_dir = winopt_dir.join("Rust");
    ensure_safe_session_dir(&rust_dir)?;
    let log_path = rust_dir.join("session.log");
    if let Ok(meta) = std::fs::symlink_metadata(&log_path)
        && (!meta.is_file() || meta.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT != 0)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe session log target",
        ));
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .custom_flags(SESSION_FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&log_path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & SESSION_FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Unsafe session log handle",
        ));
    }
    let current_len = meta.len();
    if current_len.saturating_add(line.len() as u64) <= SESSION_LOG_LIMIT as u64 {
        file.seek(SeekFrom::End(0))?;
        file.write_all(line.as_bytes())?;
        return file.flush();
    }
    let keep_budget = SESSION_LOG_TRIM_TARGET.saturating_sub(line.len());
    let start_offset = current_len.saturating_sub(keep_budget as u64);
    file.seek(SeekFrom::Start(start_offset))?;
    let mut tail = Vec::with_capacity(keep_budget);
    (&file).take(keep_budget as u64).read_to_end(&mut tail)?;
    let kept = if start_offset > 0 {
        match tail.iter().position(|&b| b == b'\n') {
            Some(pos) => &tail[pos + 1..],
            None => &[],
        }
    } else {
        &tail[..]
    };
    let mut next = Vec::with_capacity(kept.len() + line.len());
    next.extend_from_slice(kept);
    next.extend_from_slice(line.as_bytes());
    file.seek(SeekFrom::Start(0))?;
    file.set_len(0)?;
    file.write_all(&next)?;
    file.flush()
}

/// Best-effort local lifecycle log under `%LOCALAPPDATA%\WinOpt\Rust\session.log`.
/// Absence of a termination entry (`on_exit`) is not by itself proof of cause.
#[derive(Clone)]
struct SessionLog {
    base: Option<PathBuf>,
}

impl SessionLog {
    fn from_env() -> Self {
        if cfg!(test) || is_visual_test_run() {
            return Self::disabled();
        }
        Self {
            base: std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        }
    }

    #[cfg(test)]
    fn for_base(base: PathBuf) -> Self {
        Self { base: Some(base) }
    }

    fn disabled() -> Self {
        Self { base: None }
    }

    fn record(&self, page: usize, event: SessionEvent) {
        let Some(base) = &self.base else {
            return;
        };
        let line = format_session_line(page, event);
        let _ = write_session_line_to(base, &line);
    }
}
// The classic UI owns a single foreground task. Retain only its source page
// and a process-local sequence number, never the purpose, arguments or report.
#[derive(Default)]
struct AnalysisTrace {
    sequence: u64,
    page: Option<usize>,
}

impl AnalysisTrace {
    fn start(&mut self, log: &SessionLog, page: usize, args: &[String]) {
        if matches!(page, 22 | 26) && args.first().is_some_and(|arg| arg == "analysis") {
            self.sequence = self.sequence.saturating_add(1);
            self.page = Some(page);
            log.record(page, SessionEvent::AnalysisStart(self.sequence));
        }
    }

    fn finish(&mut self, log: &SessionLog, event: fn(u64) -> SessionEvent) {
        if let Some(page) = self.page.take() {
            log.record(page, event(self.sequence));
        }
    }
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
/// Linearly interpolates two premultiplied RGBA colors by `t` in `0.0..=1.0`.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let mix =
        |x: u8, y: u8| -> u8 { (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8 };
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
/// Cached Windows accessibility reduced-motion and battery-saver state.
struct MotionPolicy {
    reduced_motion: bool,
    battery_saver: bool,
    checked_at: Instant,
    applied_reduced: Option<bool>,
}
impl MotionPolicy {
    fn query_reduced_motion() -> bool {
        let mut enabled: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            )
        };
        ok != 0 && enabled == 0
    }
    fn query_battery_saver() -> bool {
        let mut status = SYSTEM_POWER_STATUS {
            ACLineStatus: 255,
            BatteryFlag: 255,
            BatteryLifePercent: 255,
            SystemStatusFlag: 0,
            BatteryLifeTime: u32::MAX,
            BatteryFullLifeTime: u32::MAX,
        };
        unsafe { GetSystemPowerStatus(&mut status) != 0 && status.SystemStatusFlag != 0 }
    }
    fn sample() -> Self {
        Self {
            reduced_motion: Self::query_reduced_motion(),
            battery_saver: Self::query_battery_saver(),
            checked_at: Instant::now(),
            applied_reduced: None,
        }
    }
    fn refresh_if_needed(&mut self, ctx: &Context) {
        let focused = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, Event::WindowFocused(true)))
        });
        if focused || self.checked_at.elapsed() >= Duration::from_secs(5) {
            self.reduced_motion = Self::query_reduced_motion();
            self.battery_saver = Self::query_battery_saver();
            self.checked_at = Instant::now();
        }
    }
}
/// Applies scroll and animation timing without adding a second smoothing pass on top of egui.
fn sync_motion_and_scroll(ctx: &Context, reduced_motion: bool) {
    ctx.style_mut(|s| {
        s.animation_time = if reduced_motion { 0.0 } else { 0.14 };
        s.scroll_animation = if reduced_motion {
            style::ScrollAnimation::none()
        } else {
            style::ScrollAnimation::new(1400.0, Rangef::new(0.08, 0.22))
        };
    });
}
fn anim_factor(ctx: &Context, id: Id, active: bool, duration: f32) -> f32 {
    if duration <= 0.0 {
        if active { 1.0 } else { 0.0 }
    } else {
        ctx.animate_bool_with_time_and_easing(id, active, duration, emath::easing::cubic_out)
    }
}
fn busy_indicator(ui: &mut Ui, p: Palette, reduced_motion: bool) {
    if reduced_motion {
        let size = ui.spacing().icon_width;
        let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, "İşlem sürüyor"));
        let radius = (size * 0.36).max(4.0);
        ui.painter()
            .circle_stroke(rect.center(), radius, Stroke::new(2.0_f32, p.border));
        ui.painter().circle_filled(rect.center(), 2.5, p.accent);
    } else {
        ui.spinner();
    }
}
fn ellipsized_galley(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<Galley> {
    let mut job = text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = text::TextWrapping::truncate_at_width(max_width.max(12.0));
    painter.layout_job(job)
}
fn paint_brand_emblem(painter: &Painter, rect: Rect, p: Palette, hover_t: f32) {
    let fill = blend(p.sub, p.bg, 0.35);
    let border = blend(p.border, p.accent, 0.25 + 0.60 * hover_t);
    painter.rect_filled(rect, 7.0, fill);
    painter.rect_stroke(rect, 7.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);

    let c = rect.center();
    let baseline = c.y + 7.5;
    let bars = [
        (-7.0_f32, 7.0_f32, p.muted),
        (0.0_f32, 11.5_f32, p.fg),
        (7.0_f32, 16.0_f32, p.accent),
    ];
    for (dx, h, color) in bars {
        let bar = Rect::from_min_max(
            pos2(c.x + dx - 2.0, baseline - h),
            pos2(c.x + dx + 2.0, baseline),
        );
        painter.rect_filled(bar, 1.5, color);
    }
}
fn paint_chevron(painter: &Painter, center: Pos2, dir: f32, half: f32, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    let tip = pos2(center.x + dir * half * 0.55, center.y);
    let top = pos2(center.x - dir * half * 0.45, center.y - half);
    let bot = pos2(center.x - dir * half * 0.45, center.y + half);
    painter.line_segment([top, tip], stroke);
    painter.line_segment([tip, bot], stroke);
}
#[expect(clippy::too_many_arguments)]
fn sidebar_nav_item(
    ui: &mut Ui,
    p: Palette,
    id_salt: impl Hash,
    code: char,
    label: &str,
    selected: bool,
    starred: bool,
    busy: bool,
    enter_hint: bool,
    anim_time: f32,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    let id = ui.make_persistent_id(id_salt);
    let hover_t = anim_factor(
        ui.ctx(),
        id.with("h"),
        r.hovered() || r.has_focus(),
        anim_time,
    );
    let active_t = anim_factor(ui.ctx(), id.with("a"), selected, anim_time);
    let painter = ui.painter();

    let light = p.bg.r() > 128;
    let rest_fill = Color32::TRANSPARENT;
    let hover_fill = if light { rgb(0xe4e4e8) } else { rgb(0x232327) };
    let active_idle_fill = p
        .panel
        .lerp_to_gamma(p.accent, if light { 0.14 } else { 0.18 });
    let active_hover_fill = p
        .panel
        .lerp_to_gamma(p.accent, if light { 0.19 } else { 0.24 });
    let active_fill = blend(active_idle_fill, active_hover_fill, hover_t);
    let bg = blend(blend(rest_fill, hover_fill, hover_t), active_fill, active_t);
    if bg.a() > 0 {
        painter.rect_filled(rect, 6.0, bg);
    }
    if active_t > 0.01 {
        let stroke_col = p
            .accent
            .gamma_multiply((if light { 0.36 } else { 0.42 }) * active_t);
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0_f32, stroke_col),
            StrokeKind::Inside,
        );
        let bar_h = (16.0 * active_t).max(4.0);
        let rail =
            Rect::from_center_size(pos2(rect.left() + 2.5, rect.center().y), vec2(2.5, bar_h));
        painter.rect_filled(rail, 1.5, p.accent);
    } else if hover_t > 0.01 {
        let hover_stroke = p
            .border
            .lerp_to_gamma(p.muted, 0.28)
            .gamma_multiply(hover_t);
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(1.0_f32, hover_stroke),
            StrokeKind::Inside,
        );
    }
    if r.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }

    let icon_color = blend(blend(p.muted, p.fg, hover_t), p.accent, active_t);
    let text_color = blend(p.muted, p.fg, hover_t.max(active_t));

    let center = pos2(rect.left() + 20.0, rect.center().y);
    if code == '\u{1f514}' {
        let line = Stroke::new(1.3_f32, icon_color);
        painter.line(
            [
                (-6., 4.),
                (-4.5, 1.),
                (-4.5, -2.),
                (-4., -4.),
                (-2., -6.),
                (0., -6.5),
                (2., -6.),
                (4., -4.),
                (4.5, -2.),
                (4.5, 1.),
                (6., 4.),
                (-6., 4.),
            ]
            .map(|(x, y)| center + vec2(x, y))
            .to_vec(),
            line,
        );
        painter.line_segment([center + vec2(-1.5, 6.5), center + vec2(1.5, 6.5)], line);
    } else {
        painter.text(
            center,
            Align2::CENTER_CENTER,
            code,
            icon(code, 15.0),
            icon_color,
        );
    }

    let right_reserve = if enter_hint {
        26.0
    } else if busy || starred {
        18.0
    } else {
        8.0
    };
    let text_x = rect.left() + 38.0;
    let max_w = (rect.right() - right_reserve - text_x).max(20.0);
    let font = if selected {
        FontId::new(13.8, FontFamily::Name("bold".into()))
    } else {
        FontId::proportional(13.8)
    };
    let galley = ellipsized_galley(painter, label, font, text_color, max_w);
    painter.galley(
        pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );

    if enter_hint {
        let cap =
            Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(18.0, 16.0));
        painter.rect_filled(cap, 4.0, p.bg);
        painter.rect_stroke(cap, 4.0, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
        painter.text(
            cap.center(),
            Align2::CENTER_CENTER,
            "↵",
            FontId::monospace(10.5),
            p.muted,
        );
    } else if busy {
        painter.circle_filled(pos2(rect.right() - 11.0, rect.center().y), 3.0, p.accent);
    } else if starred {
        painter.circle_filled(
            pos2(rect.right() - 11.0, rect.center().y),
            2.2,
            p.warn.gamma_multiply(0.85),
        );
    }

    r.on_hover_cursor(CursorIcon::PointingHand)
}
fn sidebar_tweak_item(
    ui: &mut Ui,
    p: Palette,
    id_str: &str,
    title: &str,
    page_name: &str,
    enter_hint: bool,
    anim_time: f32,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    r.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, format!("{title} ({page_name})"))
    });
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    let id = ui.make_persistent_id(("tweak", id_str));
    let hover_t = anim_factor(ui.ctx(), id, r.hovered() || r.has_focus(), anim_time);
    let painter = ui.painter();

    if hover_t > 0.01 {
        let hover_fill = if p.bg.r() > 128 {
            rgb(0xe4e4e8)
        } else {
            rgb(0x232327)
        };
        painter.rect_filled(rect, 6.0, hover_fill.gamma_multiply(hover_t));
        let rail = Rect::from_center_size(
            pos2(rect.left() + 2.5, rect.center().y),
            vec2(2.5, 18.0 * hover_t),
        );
        painter.rect_filled(rail, 1.5, p.accent);
    }
    if r.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }

    let right_reserve = if enter_hint { 28.0 } else { 10.0 };
    let text_x = rect.left() + 10.0;
    let max_w = (rect.right() - right_reserve - text_x).max(20.0);
    let title_color = blend(p.fg, p.accent, hover_t * 0.25);
    let title_galley = ellipsized_galley(
        painter,
        title,
        FontId::proportional(13.0),
        title_color,
        max_w,
    );
    let sub_galley = ellipsized_galley(
        painter,
        page_name,
        FontId::proportional(11.0),
        blend(p.muted, p.accent, hover_t * 0.5),
        max_w,
    );
    painter.galley(pos2(text_x, rect.top() + 4.5), title_galley, title_color);
    painter.galley(pos2(text_x, rect.top() + 22.0), sub_galley, p.muted);

    if enter_hint {
        let cap =
            Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(18.0, 16.0));
        painter.rect_filled(cap, 4.0, p.bg);
        painter.rect_stroke(cap, 4.0, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
        painter.text(
            cap.center(),
            Align2::CENTER_CENTER,
            "↵",
            FontId::monospace(10.5),
            p.muted,
        );
    }

    r.on_hover_cursor(CursorIcon::PointingHand)
}
#[expect(clippy::too_many_arguments)]
fn icon_pill_button(
    ui: &mut Ui,
    p: Palette,
    id_salt: impl Hash,
    label: &str,
    size: Vec2,
    enabled: bool,
    active: bool,
    active_color: Color32,
    anim_time: f32,
    draw_icon: impl FnOnce(&Painter, Rect, Color32),
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let hit_size = vec2(size.x.max(32.0), size.y.max(32.0));
    let (rect, r) = ui.allocate_exact_size(hit_size, sense);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let id = ui.make_persistent_id(id_salt);
    let hover_t = anim_factor(
        ui.ctx(),
        id,
        enabled && (r.hovered() || r.has_focus()),
        anim_time,
    );
    let painter = ui.painter();

    let fill = if !enabled {
        p.panel
    } else if active {
        blend(
            active_color.gamma_multiply(0.12),
            active_color.gamma_multiply(0.20),
            hover_t,
        )
    } else {
        blend(p.panel, p.sub, hover_t)
    };
    let border = if !enabled {
        p.border.gamma_multiply(0.6)
    } else if active {
        active_color.gamma_multiply(0.45 + 0.35 * hover_t)
    } else {
        blend(p.border, p.accent, hover_t * 0.75)
    };
    let ink = if !enabled {
        p.muted.gamma_multiply(0.45)
    } else if active {
        active_color
    } else {
        blend(p.muted, p.fg, 0.35 + 0.65 * hover_t)
    };

    painter.rect_filled(rect, 6.0, fill);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if enabled && r.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    draw_icon(painter, rect, ink);
    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}
fn status_pill_width(ui: &Ui, text: &str) -> f32 {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), FontId::proportional(12.5), Color32::WHITE);
    (galley.size().x + 28.0).max(32.0)
}
#[expect(clippy::too_many_arguments)]
fn status_pill(
    ui: &mut Ui,
    p: Palette,
    id_salt: impl Hash,
    dot_color: Color32,
    text: &str,
    clickable: bool,
    enabled: bool,
    anim_time: f32,
) -> Response {
    let font = FontId::proportional(12.5);
    let raw_galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), p.fg);
    let max_text_w = (ui.max_rect().width() - 28.0).max(24.0);
    let galley = if raw_galley.size().x > max_text_w {
        ellipsized_galley(ui.painter(), text, font, p.fg, max_text_w)
    } else {
        raw_galley
    };
    let width = (galley.size().x + 28.0).max(32.0);
    let sense = if clickable && enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    r.widget_info(|| {
        WidgetInfo::labeled(
            if clickable {
                WidgetType::Button
            } else {
                WidgetType::Label
            },
            enabled,
            text,
        )
    });
    let id = ui.make_persistent_id(id_salt);
    let hover_t = anim_factor(
        ui.ctx(),
        id,
        clickable && enabled && (r.hovered() || r.has_focus()),
        anim_time,
    );
    let painter = ui.painter();

    let fill = if clickable {
        blend(p.sub, p.panel, hover_t * 0.4)
    } else {
        dot_color.gamma_multiply(0.10)
    };
    let border = if clickable {
        blend(p.border, p.accent, hover_t)
    } else {
        dot_color.gamma_multiply(0.32)
    };
    let ink = if !enabled {
        p.muted.gamma_multiply(0.6)
    } else if clickable {
        blend(p.fg, p.accent, hover_t * 0.35)
    } else {
        dot_color
    };

    painter.rect_filled(rect, 6.0, fill);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if clickable && enabled && r.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    painter.circle_filled(
        pos2(rect.left() + 11.0, rect.center().y),
        3.0,
        if enabled { dot_color } else { p.muted },
    );
    painter.galley(
        pos2(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5),
        galley,
        ink,
    );
    if clickable && enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}
fn quick_chip(
    ui: &mut Ui,
    p: Palette,
    id_salt: impl Hash,
    code: Option<char>,
    label: &str,
    enabled: bool,
    anim_time: f32,
) -> Response {
    let font = FontId::proportional(12.5);
    let raw_galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), p.fg);
    let icon_space = if code.is_some() { 18.0 } else { 0.0 };
    let max_text_w = (ui.max_rect().width() - 20.0 - icon_space).max(24.0);
    let galley = if raw_galley.size().x > max_text_w {
        ellipsized_galley(ui.painter(), label, font, p.fg, max_text_w)
    } else {
        raw_galley
    };
    let width = (galley.size().x + 20.0 + icon_space).max(32.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    if enabled && r.gained_focus() {
        r.scroll_to_me(None);
    }
    let id = ui.make_persistent_id(id_salt);
    let hover_t = anim_factor(
        ui.ctx(),
        id,
        enabled && (r.hovered() || r.has_focus()),
        anim_time,
    );
    let painter = ui.painter();

    let fill = blend(p.panel, p.sub, hover_t);
    let border = blend(p.border, p.accent, hover_t);
    let ink = if enabled {
        blend(p.fg, p.accent, hover_t * 0.3)
    } else {
        p.muted.gamma_multiply(0.55)
    };

    painter.rect_filled(rect, 6.0, fill);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if enabled && r.has_focus() {
        painter.rect_stroke(
            rect,
            6.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }

    let mut text_x = rect.left() + 10.0;
    if let Some(ch) = code {
        painter.text(
            pos2(rect.left() + 14.0, rect.center().y),
            Align2::CENTER_CENTER,
            ch,
            icon(ch, 13.0),
            blend(p.muted, p.accent, hover_t),
        );
        text_x += icon_space;
    }
    painter.galley(
        pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        ink,
    );
    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}
fn quick_card(
    ui: &mut Ui,
    p: Palette,
    page_idx: usize,
    sub: &str,
    accent: Color32,
    anim_time: f32,
) -> Response {
    let name = PAGES[page_idx].name;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{name} — {sub}")));
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    let id = ui.make_persistent_id(("quick-card", page_idx));
    let hover_t = anim_factor(ui.ctx(), id, r.hovered() || r.has_focus(), anim_time);
    let painter = ui.painter();

    let fill = blend(p.panel, p.sub, hover_t);
    let border = blend(p.border, p.accent, hover_t);
    painter.rect_filled(rect, 8.0, fill);
    painter.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    if r.has_focus() {
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }

    let origin = rect.left_center() + vec2(32.0, 0.0);
    let well = Rect::from_center_size(origin, vec2(38.0, 38.0));
    painter.rect_filled(
        well,
        7.0,
        blend(p.sub, accent.gamma_multiply(0.14), 0.35 + 0.65 * hover_t),
    );
    painter.rect_stroke(
        well,
        7.0,
        Stroke::new(
            1.0_f32,
            blend(p.border, accent.gamma_multiply(0.45), hover_t),
        ),
        StrokeKind::Inside,
    );
    painter.text(
        origin,
        Align2::CENTER_CENTER,
        ICONS[page_idx],
        icon(ICONS[page_idx], 18.5),
        blend(p.fg, accent, 0.45 + 0.55 * hover_t),
    );

    let text_x = origin.x + 31.0;
    let max_w = (rect.right() - 32.0 - text_x).max(32.0);
    let title_galley = ellipsized_galley(
        painter,
        name,
        FontId::new(15.0, FontFamily::Name("bold".into())),
        p.fg,
        max_w,
    );
    let sub_galley = ellipsized_galley(painter, sub, FontId::proportional(12.5), p.muted, max_w);
    painter.galley(pos2(text_x, rect.center().y - 18.5), title_galley, p.fg);
    painter.galley(pos2(text_x, rect.center().y + 3.0), sub_galley, p.muted);

    let chevron_shift = if anim_time > 0.0 { 2.5 * hover_t } else { 0.0 };
    paint_chevron(
        painter,
        pos2(rect.right() - 18.0 + chevron_shift, rect.center().y),
        1.0,
        4.5,
        blend(p.muted, p.accent, hover_t),
    );
    r.on_hover_cursor(CursorIcon::PointingHand)
}
fn quick_access_columns(available_width: f32) -> usize {
    if available_width >= 820.0 { 3 } else { 2 }
}
struct App {
    compact_requested: bool,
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
    recovery_hint: bool,
    completed_pages: Vec<usize>,
    system: (String, String),
    monitor_error: String,
    motion: MotionPolicy,
    page_changed_at: Instant,
    session_log: SessionLog,
    analysis_trace: AnalysisTrace,
    elevating: bool,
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
            if row["exclusiveGroup"] == "gaming.gpu" {
                continue;
            }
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
    (0..PAGES.len()).map(catalog).collect()
}
fn profile_catalog(cats: &[Option<Value>]) -> Value {
    let mut combined = Vec::new();
    for c in cats[2..=7].iter().flatten() {
        for row in c["tweaks"].as_array().into_iter().flatten() {
            // Per-game cards depend on a local executable and are never profile entries.
            if row["exclusiveGroup"] == "gaming.gpu" {
                continue;
            }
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
    let mut profile = serde_json::json!({});
    profile["tweaks"] = Value::Array(combined);
    profile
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
    let sub = args.get(1).map(String::as_str);
    match t {
        "games" if sub == Some("--watch-once") => {
            let key = match a.get(3)?.as_str() {
                "gaming" => "oyun",
                "competitive" => "rekabetci",
                _ => return None,
            };
            return Some(vec!["profiles".into(), "preview".into(), key.into()]);
        }
        "profiles" if matches!(sub, Some("apply" | "import")) => {
            a[1] = if sub == Some("apply") {
                "preview"
            } else {
                "preview-import"
            }
            .into();
            a.pop();
        }
        "apply" | "revert" | "startup" | "services" | "debloat" | "storage" | "games"
            if t != "games" || sub == Some("--gpu") =>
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
        "profiles" if sub == Some("restore") => {
            a[1] = "diff".into();
            a.pop();
        }
        "apps"
            if matches!(
                sub,
                Some("remove-installed" | "install" | "uninstall" | "upgrade" | "import")
            ) =>
        {
            let index = a.iter().position(|arg| arg == "--yes")?;
            a[index] = "--dry-run".into();
            if sub != Some("remove-installed") {
                a.extend(["--snapshot".into(), "new".into()]);
            }
        }
        _ => return None,
    }
    if t == "profiles"
        && a.get(1).is_some_and(|s| s == "preview")
        && a.get(2).is_some_and(|s| s == "--only")
    {
        a[1] = "review".into();
        a.extend(["--snapshot".into(), "new".into()]);
    }
    Some(a)
}
impl App {
    #[cfg(test)]
    fn new(ctx: &Context, resume: Option<String>) -> Self {
        Self::new_with_log(ctx, resume, SessionLog::from_env())
    }
    fn new_with_log(ctx: &Context, resume: Option<String>, session_log: SessionLog) -> Self {
        Self::start_desktop(ctx, resume, session_log, true)
    }
    fn start_desktop(
        ctx: &Context,
        resume: Option<String>,
        session_log: SessionLog,
        check_updates: bool,
    ) -> Self {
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
        settings.light = settings
            .appearance(ctx.system_theme().map(|t| t == Theme::Light))
            .0;
        settings.stars.retain(|i| *i < PAGES.len());
        settings.recent.retain(|i| *i < PAGES.len());
        settings.recent.truncate(4);
        let admin = unsafe { IsUserAnAdmin() != 0 };
        // Unit tests may read real UI preferences but must never trigger downloads.
        let auto = !cfg!(test)
            && check_updates
            && resume.is_none()
            && !admin
            && cfg!(target_arch = "x86_64")
            && settings.auto_update
            && !cfg!(feature = "image");
        let motion = MotionPolicy::sample();
        let initial_reduced = motion.reduced_motion || motion.battery_saver || settings.slow;
        Palette::get(settings.light).apply(ctx, settings.light);
        ctx.options_mut(|opt| {
            opt.input_options.line_scroll_speed = 42.0;
        });
        sync_motion_and_scroll(ctx, initial_reduced);
        let mut metrics = Metrics::default();
        metrics.sample();
        let now = Instant::now();
        let mut app = Self {
            compact_requested: false,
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
            finder: Vec::new(),
            cats: Vec::new(),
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
            recovery_hint: session_log
                .base
                .as_deref()
                .is_some_and(pending_game_session),
            completed_pages: Vec::new(),
            system: facts(),
            monitor_error: String::new(),
            motion,
            page_changed_at: now,
            session_log: SessionLog::disabled(),
            analysis_trace: AnalysisTrace::default(),
            elevating: false,
        };
        if let Some(token) = resume {
            app.ensure_catalogs();
            if let Some(page) = catalog_session::restore(&token, &mut app.cats, &mut app.states) {
                app.change(page);
                app.notice =
                    "Seçimler taşındı. Ayarları denetledikten sonra yeniden onaylayın.".into();
            } else {
                app.notice = "Önceki seçim doğrulanamadı. Hiçbir ayar uygulanmadı.".into();
            }
        }
        app.session_log = session_log;
        app.session_log.record(app.page, SessionEvent::AppInit);
        app
    }
    fn finish_elevation(&mut self, ctx: &Context, launched: bool) {
        if launched {
            self.elevating = true;
            self.session_log
                .record(self.page, SessionEvent::ElevateClose);
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.notice = "Yönetici oturumu açılmadı. Seçimleriniz korundu.".into();
        }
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
        let launched = elevate(token.as_deref());
        self.finish_elevation(ctx, launched);
    }
    fn effective_low_power(&self) -> bool {
        self.settings.slow || self.motion.battery_saver
    }
    fn effective_reduced_motion(&self) -> bool {
        self.motion.reduced_motion || self.effective_low_power()
    }
    fn anim_time(&self) -> f32 {
        if self.effective_reduced_motion() {
            0.0
        } else {
            0.14
        }
    }
    fn page_transition_t(&self, ctx: &Context) -> f32 {
        if self.effective_reduced_motion()
            || (cfg!(feature = "image") && std::env::var_os("WINOPT_VISUAL_TEST").is_some())
        {
            return 1.0;
        }
        let elapsed = self.page_changed_at.elapsed().as_secs_f32();
        let raw = (elapsed / 0.14).clamp(0.0, 1.0);
        if raw < 1.0 {
            ctx.request_repaint();
        }
        emath::easing::cubic_out(raw)
    }
    fn save_ui(&mut self, ctx: &Context) {
        Palette::get(self.settings.light).apply(ctx, self.settings.light);
        let reduced = self.effective_reduced_motion();
        sync_motion_and_scroll(ctx, reduced);
        self.motion.applied_reduced = Some(reduced);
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
    fn ensure_catalogs(&mut self) {
        if self.cats.is_empty() {
            self.cats = catalogs();
        }
    }
    fn change(&mut self, i: usize) {
        self.completed_pages.retain(|page| *page != i);
        self.settings.reveal_page(i);
        if matches!(i, 2..=8 | 22) {
            self.ensure_catalogs();
            if i == 22 && self.cats[22].is_none() {
                self.cats[22] = Some(profile_catalog(&self.cats));
            }
        }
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
            self.analysis_trace
                .finish(&self.session_log, SessionEvent::AnalysisCancel);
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
        if self.page != i {
            self.session_log.record(i, SessionEvent::PageChange);
        }
        self.page = i;
        self.page_changed_at = Instant::now();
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
        self.analysis_trace.start(&self.session_log, i, &args);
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
                if (2..=7).contains(&i) && a.first().is_some_and(|s| s == "apply") {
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
                && job.args.first().is_some_and(|s| s == "audit")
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
                // Receipt only describes worker delivery. The scan validates the report separately.
                let received = r.is_ok();
                self.scans[usize::from(i == 22)].receive(&job.args, job.write, r);
                self.analysis_trace.finish(
                    &self.session_log,
                    if received {
                        SessionEvent::AnalysisReceived
                    } else {
                        SessionEvent::AnalysisFailed
                    },
                );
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
            self.note_completion(i);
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
            let low_power = self.effective_low_power();
            let interval = Duration::from_secs(if low_power { 3 } else { 1 });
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
                let sensor_secs = if self.effective_low_power() { 6 } else { 2 };
                self.sensor_due = Instant::now() + Duration::from_secs(sensor_secs);
            }
        }
        if self.page == 9 {
            self.net.poll(
                ctx,
                &self.states[9].input,
                self.effective_low_power(),
                &mut self.metrics.traffic,
                &mut self.monitor_error,
            );
        }
    }
    fn note_completion(&mut self, page: usize) {
        if self.page != page {
            self.completed_pages.retain(|p| *p != page);
            self.completed_pages.insert(0, page);
        }
    }

    fn sidebar(&mut self, ctx: &Context, p: Palette) {
        let mut save_groups = false;
        let anim_time = self.anim_time();
        let reduced_motion = self.effective_reduced_motion();
        let active_task_page = self.task.as_ref().map(|(page, _)| *page);
        SidePanel::left("left")
            .exact_width(234.0)
            .resizable(false)
            .frame(Frame::new().inner_margin(Margin::ZERO).fill(p.panel))
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                ui.painter().vline(
                    panel_rect.right() - 0.5,
                    panel_rect.y_range(),
                    Stroke::new(1.0_f32, p.border),
                );
                let mut target: Option<(usize, Option<&str>)> = None;
                Frame::new()
                    .inner_margin(Margin::symmetric(14, 14))
                    .show(ui, |ui| {
                        // Brand header
                        let (brand_rect, brand_resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        brand_resp.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                "WinOpt Rust — Genel bakış",
                            )
                        });
                        let brand_hover = anim_factor(
                            ctx,
                            Id::new("brand-hover"),
                            brand_resp.hovered() || brand_resp.has_focus(),
                            anim_time,
                        );
                        let emblem_rect = Rect::from_min_size(
                            pos2(brand_rect.left(), brand_rect.center().y - 16.0),
                            vec2(32.0, 32.0),
                        );
                        paint_brand_emblem(ui.painter(), emblem_rect, p, brand_hover);

                        let title_x = emblem_rect.right() + 10.0;
                        let title_galley = ui.painter().layout_no_wrap(
                            "WinOpt".into(),
                            FontId::new(17.5, FontFamily::Name("bold".into())),
                            p.fg,
                        );
                        let title_pos = pos2(title_x, brand_rect.top() + 3.0);
                        ui.painter().galley(title_pos, title_galley.clone(), p.fg);

                        let tag_rect = Rect::from_min_size(
                            pos2(
                                title_x + title_galley.size().x + 7.0,
                                brand_rect.top() + 5.5,
                            ),
                            vec2(40.0, 16.0),
                        );
                        ui.painter()
                            .rect_filled(tag_rect, 4.0, p.accent.gamma_multiply(0.11));
                        ui.painter().rect_stroke(
                            tag_rect,
                            4.0,
                            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.35)),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            tag_rect.center(),
                            Align2::CENTER_CENTER,
                            "RUST",
                            FontId::new(9.5, FontFamily::Name("bold".into())),
                            p.accent,
                        );

                        let ver_dot = if self.admin { p.green } else { p.muted };
                        ui.painter().circle_filled(
                            pos2(title_x + 3.0, brand_rect.bottom() - 7.5),
                            2.5,
                            ver_dot,
                        );
                        ui.painter().text(
                            pos2(title_x + 9.5, brand_rect.bottom() - 7.5),
                            Align2::LEFT_CENTER,
                            concat!("v", env!("CARGO_PKG_VERSION")),
                            FontId::monospace(10.5),
                            p.muted,
                        );
                        if brand_resp.has_focus() {
                            ui.painter().rect_stroke(
                                brand_rect.expand(2.0),
                                8.0,
                                Stroke::new(1.5_f32, p.accent),
                                StrokeKind::Inside,
                            );
                        }
                        if brand_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Genel bakışa dön")
                            .clicked()
                        {
                            target = Some((0, None));
                        }

                        ui.add_space(10.0);

                        // Unified search bar + Ctrl+K badge
                        let search_bg_idx = ui.painter().add(Shape::Noop);
                        let search_w = ui.available_width();
                        let search_outer = ui.allocate_ui_with_layout(
                            vec2(search_w, 34.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_min_size(vec2(search_w, 34.0));
                                ui.add_space(28.0);
                                let right_reserve = if self.query.is_empty() { 54.0 } else { 28.0 };
                                let edit_w = (ui.available_width() - right_reserve).max(40.0);
                                ui.add_sized(
                                    [edit_w, 24.0],
                                    TextEdit::singleline(&mut self.query)
                                        .frame(false)
                                        .font(FontId::proportional(13.5))
                                        .hint_text(
                                            RichText::new("Ekran veya ayar")
                                                .size(13.0)
                                                .color(p.muted),
                                        ),
                                )
                            },
                        );
                        let search_rect = search_outer.response.rect;
                        let search_resp = search_outer.inner;
                        let icon_hit_rect = search_rect.with_max_x(search_rect.left() + 28.0);
                        let icon_resp =
                            ui.interact(icon_hit_rect, Id::new("search-icon-hit"), Sense::click());
                        icon_resp.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, true, "Aramaya odaklan")
                        });
                        let icon_focused = icon_resp.has_focus();
                        if icon_resp.on_hover_cursor(CursorIcon::Text).clicked() {
                            search_resp.request_focus();
                        }
                        let search_focused = search_resp.has_focus();
                        let search_hovered = ui.rect_contains_pointer(search_rect);
                        let search_focus_t =
                            anim_factor(ctx, Id::new("search-focus"), search_focused, anim_time);
                        let search_hover_t =
                            anim_factor(ctx, Id::new("search-hover"), search_hovered, anim_time);

                        let s_fill =
                            blend(p.bg, p.accent.gamma_multiply(0.05), search_focus_t * 0.85);
                        let s_stroke = blend(
                            blend(p.border, p.muted, search_hover_t * 0.65),
                            p.accent,
                            search_focus_t,
                        );
                        let stroke_w = if search_focused { 1.5_f32 } else { 1.0_f32 };
                        let mut bg_shapes = vec![
                            Shape::rect_filled(search_rect, 6.0, s_fill),
                            Shape::rect_stroke(
                                search_rect,
                                6.0,
                                Stroke::new(stroke_w, s_stroke),
                                StrokeKind::Inside,
                            ),
                        ];
                        if icon_focused {
                            bg_shapes.push(Shape::rect_stroke(
                                icon_hit_rect.shrink(1.5),
                                4.5,
                                Stroke::new(1.5_f32, p.accent),
                                StrokeKind::Inside,
                            ));
                        }
                        let icon_col = blend(
                            p.muted,
                            p.accent,
                            search_focus_t.max(if icon_focused { 1.0 } else { 0.0 }),
                        );
                        let icon_center = pos2(search_rect.left() + 14.0, search_rect.center().y);
                        let ring = icon_center + vec2(-1.2, -1.2);
                        bg_shapes.push(Shape::circle_stroke(
                            ring,
                            4.2,
                            Stroke::new(1.4_f32, icon_col),
                        ));
                        bg_shapes.push(Shape::line_segment(
                            [ring + vec2(3.0, 3.0), ring + vec2(6.0, 6.0)],
                            Stroke::new(1.5_f32, icon_col),
                        ));
                        ui.painter().set(search_bg_idx, Shape::Vec(bg_shapes));

                        if self.query.is_empty() {
                            let cap_rect = Rect::from_center_size(
                                pos2(search_rect.right() - 27.0, search_rect.center().y),
                                vec2(44.0, 20.0),
                            );
                            let cap_resp =
                                ui.interact(cap_rect, Id::new("search-hotkey"), Sense::click());
                            cap_resp.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    "Aramaya odaklan (Ctrl+K)",
                                )
                            });
                            let cap_focused = cap_resp.has_focus();
                            let cap_hover = anim_factor(
                                ctx,
                                Id::new("cap-hover"),
                                cap_resp.hovered() || cap_focused,
                                anim_time,
                            );
                            ui.painter().rect_filled(
                                cap_rect,
                                5.0,
                                blend(p.panel, p.sub, cap_hover),
                            );
                            ui.painter().rect_stroke(
                                cap_rect,
                                5.0,
                                Stroke::new(
                                    if cap_focused { 1.5_f32 } else { 1.0_f32 },
                                    blend(
                                        p.border,
                                        p.accent,
                                        if cap_focused { 1.0 } else { cap_hover * 0.7 },
                                    ),
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                cap_rect.center(),
                                Align2::CENTER_CENTER,
                                "Ctrl+K",
                                FontId::monospace(10.0),
                                blend(p.muted, p.fg, cap_hover),
                            );
                            if cap_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("Arama kutusuna odaklan (Ctrl+K)")
                                .clicked()
                            {
                                search_resp.request_focus();
                            }
                        } else {
                            let clear_rect = Rect::from_center_size(
                                pos2(search_rect.right() - 15.0, search_rect.center().y),
                                vec2(20.0, 20.0),
                            );
                            let clear_resp =
                                ui.interact(clear_rect, Id::new("search-clear"), Sense::click());
                            clear_resp.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, "Aramayı temizle")
                            });
                            let clear_focused = clear_resp.has_focus();
                            let clear_hover = anim_factor(
                                ctx,
                                Id::new("clear-hover"),
                                clear_resp.hovered() || clear_focused,
                                anim_time,
                            );
                            if clear_hover > 0.01 {
                                ui.painter().rect_filled(
                                    clear_rect,
                                    5.0,
                                    p.sub.gamma_multiply(clear_hover),
                                );
                            }
                            if clear_focused {
                                ui.painter().rect_stroke(
                                    clear_rect,
                                    5.0,
                                    Stroke::new(1.5_f32, p.accent),
                                    StrokeKind::Inside,
                                );
                            }
                            ui.painter().text(
                                clear_rect.center() + vec2(0.0, -0.5),
                                Align2::CENTER_CENTER,
                                "×",
                                FontId::proportional(14.5),
                                blend(p.muted, p.fg, clear_hover),
                            );
                            if clear_resp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("Aramayı temizle (Esc)")
                                .clicked()
                            {
                                self.query.clear();
                                search_resp.request_focus();
                            }
                        }

                        let reveal = ctx.data_mut(|d| {
                            let last = d.get_temp::<usize>(Id::new("active-navigation"));
                            d.insert_temp(Id::new("active-navigation"), self.page);
                            last != Some(self.page)
                        });
                        if self.pending.is_none()
                            && self.access.is_none()
                            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::K))
                        {
                            search_resp.request_focus();
                        }
                        if self.pending.is_none()
                            && self.access.is_none()
                            && !self.query.is_empty()
                            && ctx.input(|i| i.key_pressed(Key::Escape))
                        {
                            self.query.clear();
                        }

                        let q = fold(self.query.trim());
                        if !q.is_empty() && self.finder.is_empty() {
                            if self.cats.is_empty() {
                                self.cats = catalogs();
                            }
                            self.finder = tweak_links(&self.cats);
                        }
                        ui.add_space(4.0);

                        if q.is_empty() {
                            for i in [0, 1] {
                                if sidebar_nav_item(
                                    ui,
                                    p,
                                    ("pinned", i),
                                    ICONS[i],
                                    PAGES[i].name,
                                    self.page == i,
                                    self.settings.stars.contains(&i),
                                    active_task_page == Some(i),
                                    false,
                                    anim_time,
                                )
                                .clicked()
                                {
                                    target = Some((i, None));
                                }
                            }
                            ui.separator();
                        }
                        let footer_reserve = 92.0;
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.5;
                            ScrollArea::vertical()
                                .id_salt(("navigation", &q))
                                .auto_shrink([false, false])
                                .animated(!reduced_motion)
                                .max_height((ui.available_height() - footer_reserve).max(140.0))
                                .show(ui, |ui| {
                                    let fav = self
                                        .settings
                                        .stars
                                        .iter()
                                        .copied()
                                        .filter(|i| !matches!(i, 0 | 1 | 25))
                                        .collect::<Vec<_>>();
                                    let mut first = None;
                                    let mut any_group_shown = false;
                                    for &(name, group) in
                                        std::iter::once(&("FAVORİLER", fav.as_slice()))
                                            .chain(GROUPS.iter())
                                    {
                                        let mut shown = false;
                                        for &i in group {
                                            if q.is_empty() && matches!(i, 0 | 1 | 25) {
                                                continue;
                                            }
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
                                                if any_group_shown {
                                                    ui.add_space(4.0);
                                                }
                                                let collapsed =
                                                    self.settings.collapsed.contains(name);
                                                if group_heading(
                                                    ui,
                                                    p,
                                                    name,
                                                    collapsed,
                                                    !q.is_empty(),
                                                    anim_time,
                                                ) {
                                                    if !self.settings.collapsed.remove(name) {
                                                        self.settings
                                                            .collapsed
                                                            .insert(name.to_owned());
                                                    }
                                                    save_groups = true;
                                                }
                                                shown = true;
                                                any_group_shown = true;
                                                if q.is_empty()
                                                    && self.settings.collapsed.contains(name)
                                                {
                                                    break;
                                                }
                                            }
                                            let is_first = first.is_none();
                                            first.get_or_insert((i, None));
                                            let row = sidebar_nav_item(
                                                ui,
                                                p,
                                                ("nav-item", name, i),
                                                ICONS[i],
                                                page.name,
                                                i == self.page,
                                                name != "FAVORİLER"
                                                    && self.settings.stars.contains(&i),
                                                active_task_page == Some(i),
                                                !q.is_empty() && search_focused && is_first,
                                                anim_time,
                                            );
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
                                                ui.add_space(9.0);
                                                let (hdr_rect, _) = ui.allocate_exact_size(
                                                    vec2(ui.available_width(), 16.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().text(
                                                    pos2(
                                                        hdr_rect.left() + 8.0,
                                                        hdr_rect.center().y,
                                                    ),
                                                    Align2::LEFT_CENTER,
                                                    "AYARLAR",
                                                    FontId::new(
                                                        10.5,
                                                        FontFamily::Name("bold".into()),
                                                    ),
                                                    p.muted,
                                                );
                                                ui.add_space(2.0);
                                            }
                                            let dest = (link.page, Some(link.id.as_str()));
                                            let is_first = first.is_none();
                                            first.get_or_insert(dest);
                                            let item = sidebar_tweak_item(
                                                ui,
                                                p,
                                                &link.id,
                                                &link.title,
                                                PAGES[link.page].name,
                                                search_focused && is_first,
                                                anim_time,
                                            )
                                            .on_hover_text(format!(
                                                "{}\n{} · {}",
                                                link.title, PAGES[link.page].name, link.id
                                            ));
                                            if item.clicked() {
                                                target = Some(dest);
                                            }
                                        }
                                    }
                                    if first.is_none() {
                                        ui.add_space(14.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("Ekran veya ayar bulunamadı.")
                                                    .size(13.0)
                                                    .color(p.muted),
                                            );
                                            ui.add_space(2.0);
                                            ui.label(
                                                RichText::new("Esc ile temizle")
                                                    .size(11.5)
                                                    .color(p.muted.gamma_multiply(0.8)),
                                            );
                                        });
                                    }
                                    if search_resp.lost_focus()
                                        && ctx.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        target = first;
                                    }
                                });
                        });

                        ui.add_space(4.0);
                        let sep_rect = ui.available_rect_before_wrap();
                        ui.painter().hline(
                            sep_rect.x_range(),
                            sep_rect.top(),
                            Stroke::new(1.0_f32, p.border),
                        );
                        ui.add_space(6.0);
                        let count = self.completed_pages.len();
                        let title = if count == 0 {
                            "Bildirimler".to_owned()
                        } else {
                            format!("Bildirimler  ·  {count}")
                        };
                        let inbox = sidebar_nav_item(
                            ui,
                            p,
                            "inbox",
                            '\u{1f514}',
                            &title,
                            false,
                            false,
                            count > 0,
                            false,
                            anim_time,
                        );
                        Popup::menu(&inbox).width(260.).show(|ui| {
                            ui.set_min_width(240.);
                            ui.label(bold("Arka plan sonuçları", 15.));
                            ui.separator();
                            if count == 0 {
                                ui.colored_label(p.muted, "Bekleyen bildirim yok.");
                            } else {
                                ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                                    for &page in &self.completed_pages {
                                        if ui
                                            .add_sized(
                                                [ui.available_width(), 32.],
                                                Button::new(PAGES[page].name),
                                            )
                                            .clicked()
                                        {
                                            target = Some((page, None));
                                            ui.close();
                                        }
                                    }
                                });
                                if ui.button("Bildirimleri temizle").clicked() {
                                    self.completed_pages.clear();
                                    ui.close();
                                }
                            }
                        });
                        if sidebar_nav_item(
                            ui,
                            p,
                            ("nav-item", "footer", 25usize),
                            '',
                            "Ayarlar ve sürüm",
                            self.page == 25,
                            self.settings.stars.contains(&25),
                            active_task_page == Some(25),
                            false,
                            anim_time,
                        )
                        .clicked()
                        {
                            target = Some((25, None));
                        }
                    });

                if let Some((i, id)) = target {
                    if let Some(id) = id {
                        self.states[i].chosen_only = false;
                        self.states[i].pending_only = false;
                        self.states[i].query = id.to_owned();
                    }
                    self.query.clear();
                    self.open(i);
                }
            });
        if save_groups {
            self.save_ui(ctx);
        }
    }
    fn header(&mut self, ui: &mut Ui, p: Palette, transition_t: f32) {
        let ctx = ui.ctx().clone();
        let anim_time = self.anim_time();
        let gap = 6.0;
        let admin_text = if self.admin {
            "Yönetici"
        } else {
            "Yönetici olarak aç"
        };
        let low_power = self.effective_low_power();
        let right_w = caption::WIDTH
            + gap
            + 32.0
            + gap
            + 32.0
            + gap
            + status_pill_width(ui, admin_text)
            + if low_power {
                gap + status_pill_width(ui, "Düşük güç")
            } else {
                0.0
            };
        let nav_w = 32.0 + gap + 32.0;
        let avail_w = ui.available_width();
        caption::drag_region(ui);
        let group = GROUPS
            .iter()
            .find(|g| g.1.contains(&self.page))
            .map_or("", |g| g.0);
        let page_name = PAGES[self.page].name;

        let mut go_back = false;
        let mut go_fwd = false;
        let mut toggle_star = false;
        let mut toggle_theme = false;
        let mut do_reopen_admin = false;
        let mut open_settings = false;

        let mut draw_nav_buttons = |ui: &mut Ui| {
            if icon_pill_button(
                ui,
                p,
                "nav-back",
                "Geri",
                vec2(32.0, 32.0),
                !self.prev.is_empty(),
                false,
                p.accent,
                anim_time,
                |painter, rect, ink| paint_chevron(painter, rect.center(), -1.0, 4.5, ink),
            )
            .on_hover_text("Geri")
            .clicked()
            {
                go_back = true;
            }
            if icon_pill_button(
                ui,
                p,
                "nav-fwd",
                "İleri",
                vec2(32.0, 32.0),
                !self.next.is_empty(),
                false,
                p.accent,
                anim_time,
                |painter, rect, ink| paint_chevron(painter, rect.center(), 1.0, 4.5, ink),
            )
            .on_hover_text("İleri")
            .clicked()
            {
                go_fwd = true;
            }
        };

        let draw_breadcrumb = |ui: &mut Ui| {
            if !group.is_empty() {
                let group_w = ui
                    .painter()
                    .layout_no_wrap(
                        group.to_owned(),
                        FontId::new(11.5, FontFamily::Name("bold".into())),
                        p.muted,
                    )
                    .size()
                    .x;
                if ui.available_width() >= group_w + 72.0 {
                    ui.label(bold(group, 11.5).color(p.muted));
                    ui.label(
                        RichText::new("/")
                            .size(13.0)
                            .color(p.muted.gamma_multiply(0.6)),
                    );
                }
            }
            ui.add(Label::new(bold(page_name, 13.5).color(p.fg)).truncate());
        };

        let starred = self.settings.stars.contains(&self.page);
        let mut draw_right_controls = |ui: &mut Ui, rtl: bool| {
            let draw_star = |ui: &mut Ui, flag: &mut bool| {
                if icon_pill_button(
                    ui,
                    p,
                    "header-star",
                    if starred {
                        "Favorilerden çıkar"
                    } else {
                        "Favorilere ekle"
                    },
                    vec2(32.0, 32.0),
                    true,
                    starred,
                    p.warn,
                    anim_time,
                    |painter, rect, ink| {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            if starred { '' } else { '' },
                            icon('', 14.0),
                            ink,
                        );
                    },
                )
                .on_hover_text("Favorilere ekle veya çıkar")
                .clicked()
                {
                    *flag = true;
                }
            };
            let draw_theme = |ui: &mut Ui, flag: &mut bool| {
                if icon_pill_button(
                    ui,
                    p,
                    "header-theme",
                    "Temayı değiştir",
                    vec2(32.0, 32.0),
                    true,
                    false,
                    p.accent,
                    anim_time,
                    |painter, rect, ink| {
                        let ch = if self.settings.light { '' } else { '' };
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            ch,
                            icon(ch, 14.0),
                            ink,
                        );
                    },
                )
                .on_hover_text(if self.settings.light {
                    "Koyu temaya geç"
                } else {
                    "Açık temaya geç"
                })
                .clicked()
                {
                    *flag = true;
                }
            };
            let draw_admin = |ui: &mut Ui, flag: &mut bool| {
                if self.admin {
                    status_pill(
                        ui,
                        p,
                        "header-admin-badge",
                        p.green,
                        "Yönetici",
                        false,
                        true,
                        anim_time,
                    );
                } else if status_pill(
                    ui,
                    p,
                    "header-admin-btn",
                    p.accent,
                    "Yönetici olarak aç",
                    true,
                    self.task.is_none(),
                    anim_time,
                )
                .on_hover_text("Yönetici ayrıcalıklarıyla yeniden aç")
                .clicked()
                {
                    *flag = true;
                }
            };
            let draw_low_power = |ui: &mut Ui, flag: &mut bool| {
                if low_power
                    && status_pill(
                        ui,
                        p,
                        "header-low-power",
                        p.muted,
                        "Düşük güç",
                        true,
                        true,
                        anim_time,
                    )
                    .on_hover_text("Ölçüm sıklığı ve animasyonlar düşük güç moduna göre azaltıldı.")
                    .clicked()
                {
                    *flag = true;
                }
            };
            if rtl {
                caption::controls(ui, p, anim_time);
                draw_star(ui, &mut toggle_star);
                draw_theme(ui, &mut toggle_theme);
                draw_admin(ui, &mut do_reopen_admin);
                draw_low_power(ui, &mut open_settings);
            } else {
                draw_low_power(ui, &mut open_settings);
                draw_admin(ui, &mut do_reopen_admin);
                draw_theme(ui, &mut toggle_theme);
                draw_star(ui, &mut toggle_star);
                caption::controls(ui, p, anim_time);
            }
        };

        if avail_w >= nav_w + 10.0 + 110.0 + 8.0 + right_w {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let left_w = (avail_w - right_w - 8.0).max(nav_w);
                ui.allocate_ui_with_layout(
                    vec2(left_w, 32.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        draw_nav_buttons(ui);
                        ui.add_space(4.0);
                        draw_breadcrumb(ui);
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    draw_right_controls(ui, true);
                });
            });
        } else {
            if avail_w >= nav_w + 8.0 + right_w {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    draw_nav_buttons(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        draw_right_controls(ui, true);
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(gap, gap);
                    draw_nav_buttons(ui);
                    draw_right_controls(ui, false);
                });
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                draw_breadcrumb(ui);
            });
        }

        if go_back && let Some(i) = self.prev.pop() {
            self.next.push(self.page);
            self.change(i);
        }
        if go_fwd && let Some(i) = self.next.pop() {
            self.prev.push(self.page);
            self.change(i);
        }
        if toggle_star {
            if !self.settings.stars.remove(&self.page) {
                self.settings.stars.insert(self.page);
            }
            self.save_ui(&ctx);
        }
        if toggle_theme {
            self.settings.system_theme = false;
            self.settings.light = !self.settings.light;
            self.save_ui(&ctx);
        }
        if do_reopen_admin {
            self.reopen_admin(&ctx);
        }
        if open_settings {
            self.open(25);
        }

        ui.add_space(7.0);
        let (line_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
        ui.painter().hline(
            line_rect.x_range(),
            line_rect.top() + 0.5,
            Stroke::new(1.0_f32, p.border),
        );
        if transition_t < 1.0 {
            let sweep_w = line_rect.width() * transition_t;
            let alpha = 1.0 - transition_t * 0.65;
            ui.painter().hline(
                line_rect.left()..=(line_rect.left() + sweep_w),
                line_rect.top() + 0.5,
                Stroke::new(2.0_f32, p.accent.gamma_multiply(alpha)),
            );
        }
        ui.add_space(6.0);

        if self.recovery_hint {
            ui.horizontal_wrapped(|ui|{
                ui.colored_label(p.warn,"Açılışta oyun oturumu kaydı bulundu. Durumu kontrol edip gerekirse Oturumu kurtar’ı seçin.");
                if ui.button("Oyun kitaplığı").clicked(){self.recovery_hint=false; self.open(17);}
                if ui.button("Gizle").clicked(){self.recovery_hint=false;}
            });
        }
        if !self.notice.is_empty() {
            let light = p.bg.r() > 128;
            Frame::new()
                .fill(
                    p.panel
                        .lerp_to_gamma(p.warn, if light { 0.08 } else { 0.10 }),
                )
                .stroke(Stroke::new(
                    1.0_f32,
                    p.warn.gamma_multiply(if light { 0.42 } else { 0.38 }),
                ))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (dot_rect, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(
                            Rect::from_center_size(dot_rect.center(), vec2(3.0, 14.0)),
                            1.5,
                            p.warn,
                        );
                        ui.colored_label(p.warn, &self.notice);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Kapat").clicked() {
                                self.notice.clear();
                            }
                        });
                    });
                });
            ui.add_space(6.0);
        }
    }

    fn task_strip(&mut self, ui: &mut Ui, p: Palette) {
        if let Some((i, j)) = &self.task {
            let reduced_motion = self.effective_reduced_motion();
            Frame::new()
                .fill(p.panel)
                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.40)))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (bar_rect, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
                        ui.painter().rect_filled(
                            Rect::from_center_size(bar_rect.center(), vec2(3.0, 14.0)),
                            1.5,
                            p.accent,
                        );
                        busy_indicator(ui, p, reduced_motion);
                        ui.label(bold(PAGES[*i].name, 13.5));
                        ui.label(
                            RichText::new(format!("{} sn", j.start.elapsed().as_secs()))
                                .size(12.5)
                                .monospace()
                                .color(p.muted),
                        );
                        if j.queue() {
                            if let Some(n) = j.progress() {
                                ui.add(
                                    ProgressBar::new(n as f32 / 100.0)
                                        .desired_width(90.0)
                                        .show_percentage(),
                                );
                            }
                            if j.stopping() {
                                ui.colored_label(p.muted, "Geçerli paket bekleniyor…");
                            } else if ui.button("Kuyruğu durdur").clicked() {
                                j.stop();
                            }
                        } else if j.write {
                            ui.colored_label(p.muted, "İşlem bitene kadar bekleyin.");
                        } else if ui.button("Durdur").clicked() {
                            j.stop();
                            self.analysis_trace
                                .finish(&self.session_log, SessionEvent::AnalysisCancel);
                        }
                    });
                });
            ui.add_space(6.0);
        }
    }

    fn native_button(&mut self, ui: &mut Ui, p: Palette) {
        if p.button(ui, "Hızlı görünüm", false)
            .on_hover_text("F12 ile aynı pencerede görünümler arasında geçiş yapın")
            .clicked()
        {
            self.compact_requested = true;
        }
    }
    fn dashboard(&mut self, ui: &mut Ui, p: Palette) {
        let compact = ui.ctx().content_rect().height() < 700.0;
        let anim_time = self.anim_time();
        let top_min_w = if compact { 540.0 } else { 430.0 };
        if ui.available_width() >= top_min_w {
            ui.horizontal(|ui| {
                ui.label(bold("Genel bakış", 23.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.native_button(ui, p);
                    if p.button(ui, "Sistem analizi", true).clicked() {
                        self.open(26);
                    }
                    if compact
                        && quick_chip(
                            ui,
                            p,
                            "overview-live-compact",
                            Some(ICONS[1]),
                            "Canlı izleme",
                            true,
                            anim_time,
                        )
                        .clicked()
                    {
                        self.open(1);
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.label(bold("Genel bakış", 23.0));
                if compact
                    && quick_chip(
                        ui,
                        p,
                        "overview-live-compact",
                        Some(ICONS[1]),
                        "Canlı izleme",
                        true,
                        anim_time,
                    )
                    .clicked()
                {
                    self.open(1);
                }
                self.native_button(ui, p);
                if p.button(ui, "Sistem analizi", true).clicked() {
                    self.open(26);
                }
            });
        }
        ui.label(
            RichText::new(format!(
                "{}     •     {}{}",
                self.system.0,
                self.system.1,
                self.overview.cpu_detail()
            ))
            .size(13.5)
            .color(p.muted),
        );
        ui.add_space(4.0);
        self.metrics.draw(ui, p);
        if !compact {
            let caption = "Son 60 ölçüm   /   İşlemci, bellek ve GPU kullanımı";
            if ui.available_width() >= 520.0 {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(caption).size(12.5).color(p.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if quick_chip(
                            ui,
                            p,
                            "overview-live-open",
                            Some(ICONS[1]),
                            "Canlı izlemeyi aç",
                            true,
                            anim_time,
                        )
                        .clicked()
                        {
                            self.open(1);
                        }
                    });
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    ui.label(RichText::new(caption).size(12.5).color(p.muted));
                    if quick_chip(
                        ui,
                        p,
                        "overview-live-open",
                        Some(ICONS[1]),
                        "Canlı izlemeyi aç",
                        true,
                        anim_time,
                    )
                    .clicked()
                    {
                        self.open(1);
                    }
                });
            }
        }
        if let Some(i) = self
            .overview
            .draw(ui, p, self.task.is_some() || self.pending.is_some())
        {
            self.open(i);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(bold("Hızlı erişim", 18.0));
            ui.label(
                RichText::new("·  Sık kullanılan araçlar")
                    .size(12.5)
                    .color(p.muted),
            );
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for i in [30, 17, 18, 15] {
                if quick_chip(
                    ui,
                    p,
                    ("quick-link", i),
                    Some(ICONS[i]),
                    PAGES[i].name,
                    true,
                    anim_time,
                )
                .clicked()
                {
                    self.open(i);
                }
            }
            if quick_chip(
                ui,
                p,
                "quick-link-quality",
                Some(ICONS[27]),
                "Bağlantı kalitesi",
                self.task.is_none(),
                anim_time,
            )
            .clicked()
            {
                self.lab.select_quality();
                self.open(27);
            }
        });
        ui.add_space(6.0);
        let cards = [
            (22, "Hazır ayarları incele ve uygula", p.accent),
            (13, "Oturum açılışını düzenle", p.green),
            (16, "Geçici dosyaları önizle", p.purple),
            (24, "Değişiklik geçmişini incele", p.warn),
            (27, "Performans ve gecikmeyi ölç", p.green),
            (11, "WinGet ve Windows geçmişini gör", p.accent),
        ];
        let cols_count = quick_access_columns(ui.available_width());
        for row in cards.chunks(cols_count) {
            ui.columns(cols_count, |cols| {
                for (col, &(i, sub, c)) in cols.iter_mut().zip(row) {
                    if quick_card(col, p, i, sub, c, anim_time).clicked() {
                        self.open(i);
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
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
                        self.action(ui.ctx(), label, cmd);
                    }
                }
            }
        });
        if !self.settings.recent.is_empty() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(RichText::new("Son kullanılanlar").size(12.5).color(p.muted));
                for i in self.settings.recent.clone() {
                    if quick_chip(
                        ui,
                        p,
                        ("recent-chip", i),
                        Some(ICONS[i]),
                        PAGES[i].name,
                        true,
                        anim_time,
                    )
                    .clicked()
                    {
                        self.open(i);
                    }
                }
            });
        }
        self.states[0].output(ui, p, 0);
    }
    fn page(&mut self, ui: &mut Ui, p: Palette) {
        let i = self.page;
        let page = &PAGES[i];
        if i == 22 {
            ui.label(bold(page.name, 24.));
            ui.colored_label(p.muted, page.hint);
        }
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
                        label: if args.get(1).is_some_and(|s| s == "install") {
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
            if self.power.refresh && self.task.is_none() && self.pending.is_none() {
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
                    if self.task.is_none() && self.pending.is_none() {
                        ui.ctx().request_repaint();
                    }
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
            if self.backups.refresh && self.task.is_none() && self.pending.is_none() {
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
            if self.journals.refresh && self.task.is_none() && self.pending.is_none() {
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
                let reduced_motion = self.effective_reduced_motion();
                ui.horizontal(|ui| {
                    busy_indicator(ui, p, reduced_motion);
                    ui.label("İşlem sürüyor…");
                });
            }
            if self.task.is_none()
                && self.pending.is_none()
                && (self.driver_scan || self.drivers.refresh)
            {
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
            if self.health.refresh && self.task.is_none() && self.pending.is_none() {
                ui.ctx().request_repaint()
            }
            return;
        }
        if i == 0 {
            self.dashboard(ui, p);
            return;
        }
        if i != 22 {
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
        }
        if i == 1 {
            self.metrics.monitor(
                ui,
                p,
                self.paused,
                self.effective_low_power(),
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
                let b = p
                    .checkbox(
                        ui,
                        &mut self.settings.slow,
                        "Düşük güç modu · ölçüm sıklığını azalt",
                    )
                    .changed();
                if self.motion.battery_saver && !self.settings.slow {
                    ui.colored_label(
                        p.muted,
                        "Windows Pil Tasarrufu etkin; düşük güç davranışı otomatik uygulanıyor.",
                    );
                }
                let c = ui
                    .add_enabled_ui(!self.admin && cfg!(target_arch = "x86_64"), |ui| {
                        p.checkbox(
                            ui,
                            &mut self.settings.auto_update,
                            "Açılışta güncellemeleri indir ve kurulu sürümün kısayollarını güncelle",
                        )
                    })
                    .inner
                    .changed();
                let d = p
                    .checkbox(
                        ui,
                        &mut self.settings.auto_drivers,
                        "Sürücüler ekranını açınca Windows Update tekliflerini ara",
                    )
                    .changed();
                self.native_button(ui,p);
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
        let cat = self.cats.get(i).is_some_and(Option::is_some);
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
                    .add_enabled_ui(self.admin, |ui| {
                        p.checkbox(ui, &mut point, "Geri yükleme noktası oluştur")
                    })
                    .inner
                    .on_disabled_hover_text("Geri yükleme noktası için yönetici izni gerekir.")
                    .changed()
                {
                    self.states[i].skip_point = !point;
                }
                if !self.admin {
                    ui.colored_label(p.warn, "Yönetici izni gerekir");
                }
                p.checkbox(
                    ui,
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
                        let enabled = if i == 22 {
                            t.starts_with("profiles inspect ")
                                || !self.states[i].selected.is_empty()
                        } else {
                            !(2..=7).contains(&i)
                                || !t.starts_with("apply ")
                                || (self.states[i].audit.is_some()
                                    && !self.states[i].selected.is_empty())
                        };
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
        if i == 22 && self.states[i].selected.is_empty() {
            ui.colored_label(
                p.muted,
                "Önizlemek, uygulamak veya kaydetmek için bir profil ya da ayar seçin.",
            );
        }
        if !matches!(i, 2..=9 | 17 | 18 | 22) {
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
        if let Some(Some(cat)) = self.cats.get(i) {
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
            let label = if args.get(1).is_some_and(|s| s == "--stop") {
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
        let arg1 = r.args.get(1).map(String::as_str);
        ui.colored_label(p.warn,match r.page{
 2..=7 if catalog=>"Değişen değerler geri alma kaydına yazılır. Hedefler değişirse işlem durur.",
 26=>"Yalnızca seçtiğiniz ayarlar uygulanır. Önizlemeden sonra durum değişirse işlem durur.",
 8=>"Kaydedilen tüm DNS ölçümleri kalıcı olarak silinecek.",
            16=>"Dosyalar Geri Dönüşüm Kutusu’na taşınmadan kalıcı olarak silinir. Çökme dökümleri tanı için gerekebilir. DirectX önbelleği yeniden oluşturulurken oyunlar kısa süreli takılabilir.",
            12|31=>"Kaldırılan öğeler WinOpt üzerinden geri yüklenemez.",
            10|11|32 if matches!(arg1,Some("install"|"upgrade"|"import"))=>"WinGet kaynak ve paket lisansları kabul edilir. Windows yönetici izni isteyebilir.",
            17 if arg1==Some("--recover")=>"Bekleyen oyun oturumundaki profil değişiklikleri geri alınmaya çalışılır. İzleme sürüyorsa işlem durur.",
            17 if arg1==Some("--stop")=>"Etkin izleme durdurulur. Sonucu Durum düğmesinden kontrol edin.",
            17 if arg1==Some("--save")=>"Profil kaydedilecek. İzleme başlatılana kadar sistem ayarları değişmez.",
            17 if arg1==Some("--forget")=>"Yalnızca kayıtlı profil silinecek. Oyun dosyaları korunur.",
            17 if arg1==Some("--watch")=>"İzleme arka planda sürer. Oyun başladığında profil uygulanır ve oyun kapandığında değişiklikler geri alınır.",
            18 if arg1==Some("--watch-once")=>"Oyunu kendiniz açın. İlk eşleşen oturum için ayarlar uygulanır. Oyun kapanınca veya izleme durdurulunca WinOpt geri almayı dener.",
            18 if arg1==Some("--stop")=>"Etkin oyun izlemesi durdurulur. WinOpt oturum değişikliklerini geri almayı dener.",
            18=>"İlk ölçümde PresentMon GitHub’dan indirilir ve SHA-256 ile doğrulanır. Performans günlüğü veya yönetici izni gerekebilir.",
            19 if arg1==Some("--install")=>"Mevcut sürücü değişebilir. Devam etmeden önce yedek almanız önerilir.",
            29 if r.args.iter().any(|v|v=="--yes")=>"Windows dosyaları değişebilir. İnternet bağlantısı ve yeniden başlatma gerekebilir.",
            25 if arg1==Some("update-open")=>"Doğrulanan sürüm ayrı pencerede açılacak. Kurulu sürüme geri dönerseniz kısayollar da güncellenir.",
            25 if arg1==Some("update-install")=>"Sürüm ayrı klasöre indirilecek. Kurulu kopyada yeni sürüm bir sonraki açılışta kullanılacak.",
            _=>"Devam etmeden önce işlemi ve hedefleri inceleyin."
        });
        if catalog || (r.args.first().is_some_and(|s|s=="profiles") && arg1==Some("apply")){
            let point=self.admin && !r.args.iter().any(|a|a=="--no-restore-point");
            ui.label(if point{"Windows geri yükleme noktası istenecek. Oluşturma hata verirse işlem durur."}else{"Bu işlemde Windows geri yükleme noktası oluşturulmayacak."});
            ui.colored_label(p.muted,"WinOpt geri alma kaydı yalnızca değiştirilen ayarların önceki değerlerini tutar. Ayar yedeği ayrı oluşturulur.");
        }
        if let Some(warning)=r.preview.as_deref().and_then(|s|s.lines().find(|line|line.starts_with(crate::tweak_report::ADAPTER_WARNING))){
            ui.label(bold(warning,15.).color(p.warn));
        }
        ScrollArea::vertical().max_height(290.).show(ui,|ui|{
            if r.page==18 && arg1==Some("--watch-once")
                && let Some(exe) = r.args.get(2)
            {
                ui.label(exe);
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
    fn handle_close_request(&mut self, ctx: &Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.task.as_ref().is_some_and(|(_, j)| j.write) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.notice = "İşlem sürüyor. Tamamlandıktan sonra kapatabilirsiniz.".into();
            self.session_log
                .record(self.page, SessionEvent::CloseBlocked);
        } else if !self.elevating {
            self.session_log
                .record(self.page, SessionEvent::CloseRequested);
        }
    }
}
mod runtime;
impl App {
    fn on_exit(&mut self) {
        self.analysis_trace
            .finish(&self.session_log, SessionEvent::AnalysisCancel);
        self.session_log.record(self.page, SessionEvent::OnExit);
    }
    fn update(&mut self, ctx: &Context) {
        self.motion.refresh_if_needed(ctx);
        if self.settings.system_theme
            && !cfg!(feature = "image")
            && let Some(theme) = ctx.system_theme()
            && self.settings.light != (theme == Theme::Light)
        {
            self.settings.light = theme == Theme::Light;
            Palette::get(self.settings.light).apply(ctx, self.settings.light);
            self.motion.applied_reduced = None;
        }
        self.handle_close_request(ctx);
        #[cfg(feature = "image")]
        if let Some((page, light)) = crate::visual_test::step(
            ctx,
            self.files.ready(),
            self.overview.ready(),
            self.page == 22 && self.scans[1].ready(),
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
                if page == 22 && std::env::var_os("WINOPT_TEST_PROFILE_RESULT").is_some() {
                    self.start(
                        ctx,
                        22,
                        vec!["analysis".into(), "auto".into(), "--json".into()],
                        false,
                    );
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
                self.motion.applied_reduced = None;
            }
        }
        let reduced_motion = self.effective_reduced_motion();
        if self.motion.applied_reduced != Some(reduced_motion) {
            sync_motion_and_scroll(ctx, reduced_motion);
            self.motion.applied_reduced = Some(reduced_motion);
        }
        self.poll(ctx);
        let p = Palette::get(self.settings.light);
        self.sidebar(ctx, p);
        if self.task.is_some() {
            TopBottomPanel::bottom("active-task")
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(p.bg)
                        .inner_margin(Margin::symmetric(20, 4)),
                )
                .show(ctx, |ui| self.task_strip(ui, p));
        }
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
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(p.panel)
                        .inner_margin(Margin::symmetric(20, 10))
                        .stroke(Stroke::new(1_f32, p.border)),
                )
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
        let compact_h = ctx.content_rect().height() < 700.0;
        let transition_t = self.page_transition_t(ctx);
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(22, if compact_h { 12 } else { 15 })),
            )
            .show(ctx, |ui| {
                self.header(ui, p, transition_t);
                ScrollArea::vertical()
                    .id_salt(("screen", self.page))
                    .auto_shrink([false, false])
                    .animated(!reduced_motion)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if transition_t < 1.0 {
                            ui.set_opacity(0.84 + 0.16 * transition_t);
                        }
                        self.page(ui, p);
                    });
            });
        self.confirm(ctx, p);
        caption::resize_edges(ctx);
    }
}
pub fn run(
    resume: Option<String>,
    target: Option<(usize, Option<&'static str>)>,
    compact: bool,
    warp: bool,
) {
    let session_log = SessionLog::from_env();
    session_log.record(0, SessionEvent::Startup);
    let mut viewport = ViewportBuilder::default()
        .with_decorations(false)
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
            "200" => 2.,
            _ => 1.,
        };
        let size = if std::env::var_os("WINOPT_TEST_HEALTH_COMPACT").is_some() {
            vec2(960., 610.)
        } else {
            vec2(1180., 800.)
        };
        viewport = viewport.with_inner_size(size * factor);
    }
    if let Ok(icon) = image::load_from_memory(include_bytes!("../assets/WinOpt.png")) {
        let rgba = icon.to_rgba8();
        viewport = viewport.with_icon(IconData {
            width: rgba.width(),
            height: rgba.height(),
            rgba: rgba.into_raw(),
        });
    }
    if let Err(e) = runtime::run(
        viewport.with_title("WinOpt"),
        resume,
        target,
        session_log.clone(),
        compact,
        warp,
    ) {
        session_log.record(0, SessionEvent::RunError);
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
        let mut settings = Settings {
            slow: true,
            light: true,
            ..Default::default()
        };
        assert_eq!(settings.appearance(Some(false)), (true, true));
        settings.system_theme = true;
        assert_eq!(settings.appearance(Some(false)), (false, true));
        assert_eq!(settings.appearance(None), (true, true));
        assert!(initial_theme("\u{feff}Light\r\n").light);
        assert!(initial_theme("Default").system_theme);
        assert!(!initial_theme("Dark").light);
        let old: Settings = serde_json::from_str(r#"{"light":true}"#).unwrap();
        assert!(old.light && !old.system_theme);
    }
    #[test]
    fn overview_defers_catalogs_and_transient_gpu_rows_stay_local() {
        let ctx = Context::default();
        let mut app = App::start_desktop(&ctx, None, SessionLog::disabled(), false);
        assert!(app.cats.is_empty() && app.finder.is_empty());
        app.open(8);
        assert!(app.cats[7].is_some() && app.cats[22].is_none());
        app.open(4);
        app.states[4].select_game(app.cats[4].as_mut().unwrap(), Some(r"C:\Game.exe".into()));
        assert_eq!(tweak_links(&app.cats).len(), 106);
        app.open(22);
        let entries = |app: &App| {
            app.cats[22].as_ref().unwrap()["tweaks"]
                .as_array()
                .unwrap()
                .len()
        };
        assert_eq!(entries(&app), 106);
        let ptr = app.cats.as_ptr();
        app.open(0);
        app.open(22);
        assert_eq!(ptr, app.cats.as_ptr());
        assert_eq!(entries(&app), 106);
    }
    #[test]
    fn finder_indexes_each_setting_once_in_its_own_catalog() {
        let cats = catalogs();
        let links = tweak_links(&cats);
        assert_eq!(
            links.len(),
            profile_catalog(&cats)["tweaks"].as_array().unwrap().len()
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
    fn background_results_are_unique_and_preserve_warnings() {
        let ctx = Context::default();
        let mut app = App::start_desktop(&ctx, None, SessionLog::disabled(), false);
        app.notice = "Uyarı".into();
        for page in [25, 30, 25, 0] {
            app.note_completion(page);
        }
        assert_eq!(app.completed_pages, [25, 30]);
        assert_eq!(app.notice, "Uyarı");
        app.open(25);
        assert_eq!(app.completed_pages, [30]);
    }
    #[test]
    fn collapsed_groups_persist_and_navigation_reveals_only_the_target() {
        let mut s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.collapsed.is_empty());
        s.collapsed
            .extend(GROUPS.iter().map(|(name, _)| name.to_string()));
        let mut restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        for pinned in [0, 1, 25] {
            restored.reveal_page(pinned);
        }
        assert_eq!(restored.collapsed, s.collapsed);
        restored.reveal_page(22);
        assert!(!restored.collapsed.contains("OPTİMİZASYON"));
        assert_eq!(restored.collapsed.len(), GROUPS.len() - 1);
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
        let profile = profile_catalog(&cats);
        let items = profile["tweaks"].as_array().unwrap();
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
    #[test]
    fn color_blend_clamps_and_interpolates() {
        let a = Color32::from_rgba_premultiplied(10, 20, 30, 100);
        let b = Color32::from_rgba_premultiplied(110, 220, 230, 200);
        assert_eq!(blend(a, b, -0.5), a);
        assert_eq!(blend(a, b, 1.5), b);
        assert_eq!(
            blend(a, b, 0.5),
            Color32::from_rgba_premultiplied(60, 120, 130, 150)
        );
    }
    #[test]
    fn quick_access_grid_adapts_to_minimum_and_default_widths() {
        // 960px min window minus 234px sidebar and central margins leaves ~682px -> 2 columns.
        assert_eq!(quick_access_columns(682.0), 2);
        // 1180px default window minus 234px sidebar and central margins leaves ~902px -> 3 columns.
        assert_eq!(quick_access_columns(902.0), 3);
    }
    #[test]
    fn motion_and_scroll_respects_reduced_motion_without_zeroing_wheel_speed() {
        let ctx = Context::default();
        ctx.options_mut(|opt| opt.input_options.line_scroll_speed = 42.0);
        sync_motion_and_scroll(&ctx, true);
        let s = ctx.style();
        assert_eq!(s.animation_time, 0.0);
        assert_eq!(s.scroll_animation.duration, Rangef::new(0.0, 0.0));
        assert_eq!(ctx.options(|o| o.input_options.line_scroll_speed), 42.0);
        sync_motion_and_scroll(&ctx, false);
        let s = ctx.style();
        assert!(s.animation_time > 0.0);
        assert!(s.scroll_animation.duration.max > 0.0);
    }
    #[test]
    fn preview_handles_short_and_malformed_commands_without_panicking() {
        for short in [
            vec![],
            vec!["profiles".into()],
            vec!["games".into()],
            vec!["apps".into()],
            vec!["apply".into()],
        ] {
            assert!(
                preview(&short).is_none(),
                "unexpected preview for {short:?}"
            );
        }
    }
    #[test]
    fn usage_profile_and_overview_render_without_closing_or_panicking() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, None);
        app.task = None;
        let run_frame = |app: &mut App, time: f64| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                time: Some(time),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                app.poll(ctx);
                let p = Palette::get(app.settings.light);
                app.sidebar(ctx, p);
                let transition_t = app.page_transition_t(ctx);
                CentralPanel::default().show(ctx, |ui| {
                    app.header(ui, p, transition_t);
                    ScrollArea::vertical()
                        .id_salt(("screen", app.page))
                        .show(ui, |ui| {
                            if transition_t < 1.0 {
                                ui.set_opacity(0.84 + 0.16 * transition_t);
                            }
                            app.page(ui, p);
                        });
                });
                app.confirm(ctx, p);
            });
            let commands = &output.viewport_output[&ViewportId::ROOT].commands;
            assert!(
                !commands.iter().any(|c| matches!(c, ViewportCommand::Close)),
                "unexpected ViewportCommand::Close on page {}",
                app.page
            );
        };
        run_frame(&mut app, 0.0);
        run_frame(&mut app, 5.5);
        app.open(1);
        run_frame(&mut app, 8.0);
        app.open(22);
        app.states[22].load_preset("oyun");
        let report = crate::advice::Advice {
            purpose: "auto".into(),
            key: "dengeli".into(),
            title: "Dengeli".into(),
            description: "Dengeli güç planı".into(),
            summary: vec!["RAM 8.0 / 16.0 GiB".into()],
            pending: vec![crate::advice::Suggestion {
                id: crate::presets::PRESETS[0].ids[0].into(),
                title: "Güç planı".into(),
                description: "Dengeli".into(),
                caution: String::new(),
                moderate: false,
                admin: false,
            }],
            ..Default::default()
        };
        app.scans[1].receive(
            &["analysis".into(), "auto".into(), "--json".into()],
            false,
            Ok(serde_json::to_string(&report).unwrap()),
        );
        run_frame(&mut app, 10.0);
        app.pending = Some(Request {
            page: 18,
            label: "Onayla".into(),
            args: vec!["games".into(), "--watch-once".into()],
            preview: Some("Önizleme".into()),
        });
        run_frame(&mut app, 12.0);
        app.pending = Some(Request {
            page: 10,
            label: "Kısa komut".into(),
            args: vec!["apps".into()],
            preview: None,
        });
        run_frame(&mut app, 14.0);
        app.open(26);
        run_frame(&mut app, 16.0);
    }
    #[test]
    fn pending_modal_suppresses_page_refresh_repaints() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, None);
        assert!(app.task.is_none());
        app.settings.slow = true;
        sync_motion_and_scroll(&ctx, true);
        for (page, setup) in [
            (
                19usize,
                Box::new(|a: &mut App| {
                    a.driver_scan = true;
                }) as Box<dyn FnOnce(&mut App)>,
            ),
            (
                23usize,
                Box::new(|a: &mut App| {
                    a.backups.refresh = true;
                }),
            ),
            (
                30usize,
                Box::new(|a: &mut App| {
                    a.tools.receive(Ok("[]".into()));
                    a.tools.refresh = true;
                }),
            ),
        ] {
            app.page = page;
            setup(&mut app);
            app.pending = Some(Request {
                page,
                label: "Onayla".into(),
                args: vec!["test".into()],
                preview: Some("Önizleme".into()),
            });
            let mut last_delay = Duration::ZERO;
            for step in 0..4 {
                let output = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                        time: Some(f64::from(step) + 1.0),
                        ..Default::default()
                    },
                    |ctx| {
                        let p = Palette::get(app.settings.light);
                        CentralPanel::default().show(ctx, |ui| {
                            app.page(ui, p);
                        });
                    },
                );
                last_delay = output.viewport_output[&ViewportId::ROOT].repaint_delay;
            }
            assert!(
                last_delay > Duration::ZERO,
                "modal pending must not continuously repaint on page {page} (delay={last_delay:?})"
            );
            app.pending = None;
        }
    }
    #[test]
    fn reduced_motion_busy_indicator_is_static_and_transition_keeps_layout_stable() {
        let ctx = Context::default();
        fonts(&ctx);
        sync_motion_and_scroll(&ctx, true);
        let p = Palette::get(false);
        let run_busy = |reduced: bool, start_time: f64| {
            let mut last_delay = Duration::ZERO;
            for step in 0..4 {
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                        time: Some(start_time + f64::from(step)),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            busy_indicator(ui, p, reduced);
                        });
                    },
                );
                last_delay = out.viewport_output[&ViewportId::ROOT].repaint_delay;
            }
            last_delay
        };
        assert!(
            run_busy(true, 1.0) > Duration::ZERO,
            "reduced-motion busy indicator must not schedule continuous repaints"
        );
        assert_eq!(
            run_busy(false, 10.0),
            Duration::ZERO,
            "normal spinner should animate"
        );

        let mut app = App::new(&ctx, None);
        app.task = None;
        app.motion.reduced_motion = false;
        app.motion.battery_saver = false;
        app.settings.slow = false;
        app.page_changed_at = Instant::now();
        let mut active_top = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                time: Some(20.0),
                ..Default::default()
            },
            |ctx| {
                let transition_t = app.page_transition_t(ctx);
                CentralPanel::default().show(ctx, |ui| {
                    app.header(ui, p, transition_t);
                    ScrollArea::vertical().show(ui, |ui| {
                        if transition_t < 1.0 {
                            ui.set_opacity(0.84 + 0.16 * transition_t);
                        }
                        active_top = Some(ui.cursor().top());
                    });
                });
            },
        );
        app.settings.slow = true;
        let mut settled_top = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                time: Some(21.0),
                ..Default::default()
            },
            |ctx| {
                let transition_t = app.page_transition_t(ctx);
                assert_eq!(transition_t, 1.0);
                CentralPanel::default().show(ctx, |ui| {
                    app.header(ui, p, transition_t);
                    ScrollArea::vertical().show(ui, |ui| {
                        settled_top = Some(ui.cursor().top());
                    });
                });
            },
        );
        assert_eq!(active_top, settled_top);
    }
    #[test]
    fn modal_escape_preserves_sidebar_search_query() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, None);
        app.task = None;
        app.settings.slow = true;
        sync_motion_and_scroll(&ctx, true);
        app.query = "oyun".into();
        app.pending = Some(Request {
            page: 0,
            label: "Onayla".into(),
            args: vec!["test".into()],
            preview: Some("Önizleme".into()),
        });
        let run = |app: &mut App, time: f64, esc: bool| {
            let events = if esc {
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            } else {
                vec![]
            };
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let p = Palette::get(app.settings.light);
                    app.sidebar(ctx, p);
                    app.confirm(ctx, p);
                },
            );
        };
        run(&mut app, 1.0, false);
        run(&mut app, 2.0, true);
        assert!(app.pending.is_none(), "Esc should close the modal");
        assert_eq!(app.query, "oyun", "Esc inside modal must not clear search");

        run(&mut app, 3.0, true);
        assert!(
            app.query.is_empty(),
            "Esc outside modal should clear the search query"
        );
    }
    #[test]
    fn pill_and_chip_targets_are_32px_and_narrow_header_has_no_overlap() {
        let ctx = Context::default();
        fonts(&ctx);
        let p = Palette::get(false);
        let mut icon_rect = Rect::NOTHING;
        let mut pill_rect = Rect::NOTHING;
        let mut chip_rect = Rect::NOTHING;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    icon_rect = icon_pill_button(
                        ui,
                        p,
                        "test-icon",
                        "Test",
                        vec2(28.0, 28.0),
                        true,
                        false,
                        p.accent,
                        0.0,
                        |_, _, _| {},
                    )
                    .rect;
                    pill_rect =
                        status_pill(ui, p, "test-pill", p.accent, "Durum", true, true, 0.0).rect;
                    chip_rect =
                        quick_chip(ui, p, "test-chip", Some(ICONS[1]), "Hızlı", true, 0.0).rect;
                });
            },
        );
        assert!(icon_rect.width() >= 32.0 && icon_rect.height() >= 32.0);
        assert!(pill_rect.height() >= 32.0);
        assert!(chip_rect.height() >= 32.0);

        fn collect_header_boxes(
            shape: &Shape,
            controls: &mut Vec<Rect>,
            texts: &mut Vec<(String, Rect)>,
        ) {
            match shape {
                Shape::Rect(r) if (20.0..=40.0).contains(&r.rect.height()) => {
                    if !controls.contains(&r.rect) {
                        controls.push(r.rect);
                    }
                }
                Shape::Text(t) => {
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    texts.push((t.galley.text().to_owned(), rect));
                }
                Shape::Vec(shapes) => {
                    for s in shapes {
                        collect_header_boxes(s, controls, texts);
                    }
                }
                _ => {}
            }
        }

        let mut app = App::new(&ctx, None);
        app.task = None;
        app.admin = false;
        app.settings.slow = true;
        app.page = 6;
        for (idx, width) in [360.0_f32, 500.0, 682.0].into_iter().enumerate() {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 500.0))),
                    time: Some(2.0 + idx as f64),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        app.header(ui, p, 1.0);
                    });
                },
            );
            let mut control_rects = Vec::new();
            let mut text_rects = Vec::new();
            for clipped in &output.shapes {
                collect_header_boxes(&clipped.shape, &mut control_rects, &mut text_rects);
            }
            assert_eq!(
                control_rects.len(),
                9,
                "expected 6 header controls and 3 window buttons at width {width}, got {control_rects:?}"
            );
            for (i, rect_a) in control_rects.iter().enumerate() {
                assert!(
                    rect_a.height() >= 32.0,
                    "control hit height should be >= 32px at width {width}, got {}",
                    rect_a.height()
                );
                for rect_b in &control_rects[i + 1..] {
                    assert!(
                        !rect_a.intersects(*rect_b),
                        "header controls {rect_a:?} and {rect_b:?} overlap at width {width}"
                    );
                }
            }
            if let Some((label, title_rect)) =
                text_rects.iter().find(|(text, _)| text.contains("Kişisel"))
            {
                for ctrl_rect in &control_rects {
                    assert!(
                        !title_rect.intersects(*ctrl_rect),
                        "breadcrumb '{label}' ({title_rect:?}) overlaps control ({ctrl_rect:?}) at width {width}"
                    );
                }
            } else {
                panic!("expected breadcrumb text in header at width {width}, got {text_rects:?}");
            }
        }
    }
    #[test]
    fn focus_scroll_and_search_controls_support_focus_visibility() {
        let ctx = Context::default();
        let mut app = App::new(&ctx, None);
        app.task = None;
        app.settings.slow = true;
        sync_motion_and_scroll(&ctx, true);
        let p = Palette::get(false);

        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ctx| {
                app.sidebar(ctx, p);
            },
        );
        for id in ["search-icon-hit", "search-hotkey"] {
            let resp = ctx.read_response(Id::new(id)).expect(id);
            assert!(resp.sense.is_focusable(), "{id} should be focusable");
        }
        app.query = "gizlilik".into();
        ctx.memory_mut(|m| m.request_focus(Id::new("search-clear")));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1180.0, 800.0))),
                time: Some(2.0),
                ..Default::default()
            },
            |ctx| {
                app.sidebar(ctx, p);
            },
        );
        let clear_resp = ctx.read_response(Id::new("search-clear")).unwrap();
        assert!(clear_resp.sense.is_focusable());
        assert!(clear_resp.has_focus());

        let mut card_id = Id::NULL;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 220.0))),
                time: Some(3.0),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        let _ = sidebar_nav_item(
                            ui,
                            p,
                            "focus-nav",
                            ICONS[0],
                            "Genel",
                            false,
                            false,
                            false,
                            false,
                            0.0,
                        );
                        let _ = sidebar_tweak_item(
                            ui,
                            p,
                            "focus-tweak",
                            "Ayar",
                            "Gizlilik",
                            false,
                            0.0,
                        );
                        let _ = quick_chip(ui, p, "focus-chip", Some(ICONS[1]), "Hızlı", true, 0.0);
                        card_id = quick_card(ui, p, 22, "Alt başlık", p.accent, 0.0).id;
                    });
                });
            },
        );
        ctx.memory_mut(|m| m.request_focus(card_id));
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 220.0))),
                time: Some(4.0),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        let _ = sidebar_nav_item(
                            ui,
                            p,
                            "focus-nav",
                            ICONS[0],
                            "Genel",
                            false,
                            false,
                            false,
                            false,
                            0.0,
                        );
                        let _ = sidebar_tweak_item(
                            ui,
                            p,
                            "focus-tweak",
                            "Ayar",
                            "Gizlilik",
                            false,
                            0.0,
                        );
                        let _ = quick_chip(ui, p, "focus-chip", Some(ICONS[1]), "Hızlı", true, 0.0);
                        let card = quick_card(ui, p, 22, "Alt başlık", p.accent, 0.0);
                        assert!(card.has_focus());
                    });
                });
            },
        );
    }
    #[test]
    fn non_admin_restore_point_reason_is_rendered_with_readable_contrast() {
        fn collect_texts(shape: &Shape, out: &mut Vec<(String, Color32)>) {
            match shape {
                Shape::Text(text) => {
                    let color = text
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(text.fallback_color, |s| s.format.color);
                    out.push((text.galley.text().to_owned(), color));
                }
                Shape::Vec(shapes) => {
                    for s in shapes {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let ctx = Context::default();
        let mut app = App::new(&ctx, None);
        app.task = None;
        app.admin = false;
        app.settings.light = false;
        app.settings.slow = true;
        app.change(2);
        app.states[2].scan_due = false;
        let p = Palette::get(false);
        let output = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 610.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    app.page(ui, p);
                });
            },
        );
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect_texts(&clipped.shape, &mut texts);
        }
        assert!(
            texts
                .iter()
                .any(|(text, color)| text.contains("Yönetici izni gerekir") && *color == p.warn),
            "expected readable warning reason text for disabled restore point, got {texts:?}"
        );
    }
    #[test]
    fn session_log_is_bounded_and_rejects_reparse_or_non_file_targets() {
        assert!(
            SessionLog::from_env().base.is_none(),
            "tests must never write to the real user session log"
        );
        let root = std::env::temp_dir().join(format!("winopt-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        for idx in 0..800 {
            let line = format_session_line(idx % 34, SessionEvent::PageChange);
            write_session_line_to(&root, &line).unwrap();
        }
        let log_path = root.join(r"WinOpt\Rust\session.log");
        let content = std::fs::read_to_string(&log_path).unwrap();
        assert!(
            content.len() <= SESSION_LOG_LIMIT,
            "session.log exceeded limit: {}",
            content.len()
        );
        assert!(
            content
                .lines()
                .all(|l| l.starts_with("time=") && l.contains(" event="))
        );
        assert!(content.ends_with("event=page_change\n"));

        write_session_line_to(&root, &format_session_line(7, SessionEvent::OnExit)).unwrap();
        let after_exit = std::fs::read_to_string(&log_path).unwrap();
        assert!(after_exit.len() <= SESSION_LOG_LIMIT);
        assert!(after_exit.ends_with("page=7 event=on_exit\n"));

        std::fs::remove_file(&log_path).unwrap();
        std::fs::create_dir(&log_path).unwrap();
        assert!(
            write_session_line_to(&root, &format_session_line(0, SessionEvent::Startup)).is_err()
        );

        assert!(
            write_session_line_to(
                Path::new("relative"),
                &format_session_line(0, SessionEvent::Startup)
            )
            .is_err()
        );
        assert!(
            write_session_line_to(
                Path::new(r"\\server\share"),
                &format_session_line(0, SessionEvent::Startup)
            )
            .is_err()
        );
        // Best-effort wrapper ignores failures and continues without panicking.
        SessionLog::for_base(PathBuf::from("relative")).record(0, SessionEvent::Startup);

        let junction_root = root.join("junction-base");
        let target_dir = root.join("target-dir");
        std::fs::create_dir_all(&target_dir).unwrap();
        std::fs::create_dir_all(&junction_root).unwrap();
        let link = junction_root.join("WinOpt");
        let status = std::process::Command::new("cmd")
            .args([
                "/d",
                "/c",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            write_session_line_to(
                &junction_root,
                &format_session_line(0, SessionEvent::Startup)
            )
            .is_err()
        );
        assert!(!target_dir.join(r"Rust\session.log").exists());

        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn analysis_log_pairs_only_anonymous_runs_and_ignores_late_results() {
        let root = std::env::temp_dir().join(format!(
            "winopt-analysis-log-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&root).unwrap();
        let log = SessionLog::for_base(root.clone());
        let mut trace = AnalysisTrace::default();
        let args = [
            "analysis".into(),
            "sensitive-purpose".into(),
            "--json".into(),
        ];
        trace.start(&log, 22, &[]);
        trace.start(&log, 26, &["measure".into()]);
        trace.start(&log, 0, &args);
        trace.start(&log, 22, &args);
        trace.finish(&log, SessionEvent::AnalysisCancel);
        trace.finish(&log, SessionEvent::AnalysisFailed);
        trace.start(&log, 26, &args);
        trace.finish(&log, SessionEvent::AnalysisReceived);
        trace.start(&log, 22, &args);
        trace.finish(&log, SessionEvent::AnalysisFailed);
        let text = std::fs::read_to_string(root.join(r"WinOpt\Rust\session.log")).unwrap();
        assert!(!text.contains("sensitive-purpose") && !text.contains("--json"));
        assert_eq!(
            text.lines()
                .map(|line| line.split_once("page=").unwrap().1)
                .collect::<Vec<_>>(),
            [
                "22 event=analysis_start run=1",
                "22 event=analysis_cancel run=1",
                "26 event=analysis_start run=2",
                "26 event=analysis_received run=2",
                "22 event=analysis_start run=3",
                "22 event=analysis_failed run=3",
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn session_log_distinguishes_lifecycle_events_without_per_frame_writes() {
        let root = std::env::temp_dir().join(format!(
            "winopt-session-lifecycle-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let ctx = Context::default();
        let mut app = App::new_with_log(&ctx, None, SessionLog::for_base(root.clone()));
        app.task = None;

        let log_path = root.join(r"WinOpt\Rust\session.log");
        let read_events = || -> Vec<(usize, String)> {
            std::fs::read_to_string(&log_path)
                .unwrap()
                .lines()
                .map(|line| {
                    let page = line
                        .split_whitespace()
                        .find_map(|tok| tok.strip_prefix("page="))
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap();
                    let event = line
                        .split_whitespace()
                        .find_map(|tok| tok.strip_prefix("event="))
                        .unwrap()
                        .to_owned();
                    (page, event)
                })
                .collect()
        };

        assert_eq!(read_events(), vec![(0, "app_init".into())]);

        // Normal frames without close requests or page transitions must not write to disk.
        for step in 0..5 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 610.0))),
                    time: Some(f64::from(step) + 1.0),
                    ..Default::default()
                },
                |ctx| {
                    app.handle_close_request(ctx);
                },
            );
        }
        assert_eq!(read_events().len(), 1);

        app.open(4);
        app.open(4);
        assert_eq!(
            read_events(),
            vec![(0, "app_init".into()), (4, "page_change".into())]
        );

        let close_input = |time: f64| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 610.0))),
                time: Some(time),
                ..Default::default()
            };
            input
                .viewports
                .entry(ViewportId::ROOT)
                .or_default()
                .events
                .push(ViewportEvent::Close);
            input
        };

        let (tx, rx) = std::sync::mpsc::channel::<()>();
        app.task = Some((
            4,
            Job::spawn(&ctx, vec![], true, move |_, _| {
                let _ = rx.recv();
                Ok(String::new())
            }),
        ));
        let blocked_out = ctx.run(close_input(10.0), |ctx| {
            app.handle_close_request(ctx);
        });
        assert!(
            blocked_out.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::CancelClose))
        );

        app.task = None;
        drop(tx);
        let allowed_out = ctx.run(close_input(11.0), |ctx| {
            app.handle_close_request(ctx);
        });
        assert!(
            !allowed_out.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::CancelClose))
        );

        app.finish_elevation(&ctx, false);
        let elevate_out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 610.0))),
                time: Some(12.0),
                ..Default::default()
            },
            |ctx| {
                app.finish_elevation(ctx, true);
            },
        );
        assert!(
            elevate_out.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::Close))
        );
        // A follow-up viewport close notification after intentional elevation does not log a duplicate close_requested.
        let _ = ctx.run(close_input(13.0), |ctx| {
            app.handle_close_request(ctx);
        });

        app.on_exit();

        assert_eq!(
            read_events(),
            vec![
                (0, "app_init".into()),
                (4, "page_change".into()),
                (4, "close_blocked".into()),
                (4, "close_requested".into()),
                (4, "elevate_close".into()),
                (4, "on_exit".into()),
            ]
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
