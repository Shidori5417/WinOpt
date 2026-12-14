//! Worker supervision. A cancelled scan cannot leave a child process behind.
//! Never terminate a mutation in progress or retry it automatically.
use std::{
    io::Read,
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};
struct ProcessGroup(HANDLE);
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl ProcessGroup {
    fn attach(child: &std::process::Child) -> Option<Self> {
        // A group is optional inside restrictive host jobs. The child handle remains ours.
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let job = Self(h);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
            {
                return None;
            }
            Some(job)
        }
    }
}
fn drain(stream: impl Read) -> String {
    drain_limit(stream, 4)
}
fn drain_limit(mut stream: impl Read, mib: usize) -> String {
    let limit = mib * 1024 * 1024;
    let mut buf = [0; 8192];
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Ok(n) = stream.read(&mut buf) {
        if n == 0 {
            break;
        }
        let take = n.min(limit - bytes.len());
        bytes.extend_from_slice(&buf[..take]);
        truncated |= take < n;
    }
    let mut s = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        s.push_str(&format!(
            "\nÇıktı {mib} MiB ile sınırlandı. Daha dar bir filtre seçin."
        ))
    }
    s
}
pub type Report = Result<String, String>;
fn queue_job(args: &[String]) -> bool {
    matches!(args,[a,b,..] if (a=="apps"&&matches!(b.as_str(),"upgrade"|"install"|"uninstall"|"import")) || (a=="debloat" && matches!(b.as_str(),"--only"|"--profile")))
        && args.iter().any(|s| s == "--yes")
}
fn queue_log(stream: impl Read, progress: &AtomicU8) -> String {
    use std::io::{BufRead, BufReader};
    let mut output = String::new();
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        if let Some((n, total)) = line
            .strip_prefix("WINOPT_STEP ")
            .and_then(|s| s.split_once(' '))
            && let (Ok(n), Ok(total)) = (n.parse::<u32>(), total.parse::<u32>())
            && n < total
        {
            progress.store(
                (u64::from(n) * 100 / u64::from(total)) as u8,
                Ordering::Relaxed,
            );
        } else if output.len() < 4194304 {
            output.push_str(&line);
            output.push('\n');
        }
    }
    output
}
// On cancellation the CLI may not reach its own inventory cleanup.
// Only touch the exact file belonging to this child. Never follow junctions.
struct ExportCleanup(std::path::PathBuf);
impl Drop for ExportCleanup {
    fn drop(&mut self) {
        use std::{fs, os::windows::fs::MetadataExt};
        let dir = &self.0;
        let path = dir.join("inventory.json");
        for _ in 0..5 {
            if !fs::symlink_metadata(dir)
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
            {
                return;
            }
            if fs::symlink_metadata(&path)
                .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
            {
                let _ = fs::remove_file(&path);
            }
            if fs::remove_dir(dir).is_ok() {
                return;
            }
            thread::sleep(Duration::from_millis(30));
        }
    }
}
fn execute(
    mut args: Vec<String>,
    cancel: &AtomicBool,
    write: bool,
    progress: Arc<AtomicU8>,
) -> Report {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("winopt-cli.exe");
    let queue = write && queue_job(&args);
    let storage = args[0] == "storage";
    let scan = storage && args.iter().any(|s| s == "--json");
    let input = if storage
        && let Some(i) = args.iter().position(|s| s == "--only")
        && let Some(ids) = args.get_mut(i + 1)
        && ids.len() > 16000
    {
        Some(std::mem::replace(ids, "-".into()))
    } else {
        None
    };
    let mut cmd = Command::new(exe);
    let dns = args[0] == "bench" && args.iter().any(|s| s == "--json");
    if dns {
        cmd.env("WINOPT_DNS_PROGRESS", "1");
    }
    if queue {
        cmd.env("WINOPT_QUEUE_PIPE", "1");
    }
    let token = if args == ["overview", "--apps", "--json"] {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        cmd.env(crate::overview::TOKEN, nonce.to_string());
        Some(nonce)
    } else {
        None
    };
    if !write && cancel.load(Ordering::Relaxed) {
        return Err("Tarama durduruldu.".into());
    }
    let mut child = cmd
        .args(&args)
        .creation_flags(0x08000000)
        .stdin(if queue || input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("WinOpt motoru açılamadı. {e}"))?;
    let _export = token.map(|n| ExportCleanup(crate::overview::export_dir(child.id(), n)));
    let group = if write {
        None
    } else {
        ProcessGroup::attach(&child)
    };
    let stdout = child.stdout.take().ok_or("Çıktı kanalı yok")?;
    let stderr = child.stderr.take().ok_or("Hata kanalı yok")?;
    let out = thread::spawn(move || {
        if scan {
            drain_limit(stdout, 64)
        } else {
            drain(stdout)
        }
    });
    if let Some(input) = input
        && let Some(mut pipe) = child.stdin.take()
    {
        use std::io::Write;
        let _ = pipe.write_all(input.as_bytes());
    }
    let err = thread::spawn(move || {
        if queue || dns {
            queue_log(stderr, &progress)
        } else {
            drain(stderr)
        }
    });
    let start = Instant::now();
    let limit = match args[0].as_str() {
        "sensor-data" => 20,
        "overview" => 90,
        _ => 900,
    };
    let status = loop {
        if queue
            && cancel.load(Ordering::Relaxed)
            && let Some(mut pipe) = child.stdin.take()
        {
            use std::io::Write;
            let _ = pipe.write_all(&[1]);
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if !write && (cancel.load(Ordering::Relaxed) || start.elapsed().as_secs() >= limit) {
            drop(group);
            let _ = child.kill();
            let _ = child.wait();
            return Err(if cancel.load(Ordering::Relaxed) {
                "Tarama durduruldu."
            } else {
                "Süre doldu. Yeniden deneyin."
            }
            .into());
        }
        thread::sleep(Duration::from_millis(100))
    };
    drop(group);
    let mut s = out.join().map_err(|_| "Çıktı okunamadı")?;
    let e = err.join().map_err(|_| "Hata iletisi okunamadı")?;
    if !e.is_empty() {
        s.push('\n');
        s.push_str(&e);
    }
    if status.success() {
        Ok(s)
    } else if s.trim().is_empty() {
        Err(format!("İşlem başarısız. {status}"))
    } else {
        Err(s)
    }
}
static OVERVIEW_WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct OverviewGuard;
impl OverviewGuard {
    fn register() -> Self {
        OVERVIEW_WORKERS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for OverviewGuard {
    fn drop(&mut self) {
        OVERVIEW_WORKERS.fetch_sub(1, Ordering::SeqCst);
    }
}
// Only after the window has closed. Navigation never waits on a worker.
pub fn finish_overview() {
    let start = Instant::now();
    while OVERVIEW_WORKERS.load(Ordering::SeqCst) > 0 && start.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(15));
    }
}
pub struct Job {
    pub args: Vec<String>,
    pub write: bool,
    pub start: Instant,
    progress: Arc<AtomicU8>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Report>,
}
impl Job {
    pub fn new(ctx: &eframe::egui::Context, args: Vec<String>, write: bool) -> Self {
        let copy = args.clone();
        if args.first().is_some_and(|cmd| cmd == "maintenance") {
            // Servicing can exceed the scan deadline. Never interrupt it, even during verification.
            return Self::spawn(ctx, args, true, move |_, progress| {
                crate::maintenance::run(
                    &copy[1..].iter().map(String::as_str).collect::<Vec<_>>(),
                    progress,
                )
            });
        }
        Self::spawn(ctx, args, write, move |token, progress| {
            execute(copy, token, write, progress.clone())
        })
    }
    pub fn progress(&self) -> Option<u8> {
        let v = self.progress.load(Ordering::Relaxed);
        (v <= 100).then_some(v)
    }
    pub fn save_text(ctx: &eframe::egui::Context, path: String, body: String) -> Self {
        Self::save_report(ctx, path, body, "frames", "txt")
    }
    pub fn save_network(ctx: &eframe::egui::Context, path: String, body: String) -> Self {
        Self::save_report(ctx, path, body, "traffic", "json")
    }
    fn save_report(
        ctx: &eframe::egui::Context,
        path: String,
        body: String,
        module: &str,
        ext: &'static str,
    ) -> Self {
        Self::spawn(
            ctx,
            vec![module.into(), "--export".into(), path.clone()],
            true,
            move |_, _| {
                use std::io::Write;
                if !std::path::Path::new(&path)
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext))
                {
                    return Err(format!("Yeni bir .{ext} dosyası seçin."));
                }
                let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
                file.write_all(body.as_bytes())
                    .and_then(|_| file.sync_all())
                    .map_err(|e| e.to_string())?;
                Ok(format!("Rapor kaydedildi • {path}"))
            },
        )
    }
    pub(crate) fn spawn(
        ctx: &eframe::egui::Context,
        args: Vec<String>,
        write: bool,
        op: impl FnOnce(&AtomicBool, &Arc<AtomicU8>) -> Report + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let token = cancel.clone();
        let progress = Arc::new(AtomicU8::new(255));
        let meter = progress.clone();

        let ctx = ctx.clone();
        let overview = args
            .first()
            .is_some_and(|s| s == "overview")
            .then(OverviewGuard::register);
        thread::spawn(move || {
            let result = op(&token, &meter);
            drop(overview);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self {
            args,
            write,
            start: Instant::now(),
            progress,
            cancel,
            rx,
        }
    }
    pub fn poll(&self) -> Option<Report> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(_) => Some(Err("Çalışan işlem sonlandı.".into())),
        }
    }
    pub fn stop(&self) {
        if !self.write || self.queue() {
            self.cancel.store(true, Ordering::Relaxed);
        }
    }
    pub fn queue(&self) -> bool {
        self.write && queue_job(&self.args)
    }
    pub fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_does_not_swallow_diagnostics_or_enable_killing_writes() {
        let progress = AtomicU8::new(255);
        let s = queue_log(
            &b"WINOPT_STEP 1 3\nwarning\nWINOPT_STEP 0 0\n"[..],
            &progress,
        );
        assert_eq!(progress.load(Ordering::Relaxed), 33);
        assert_eq!(s, "warning\nWINOPT_STEP 0 0\n");
        assert!(queue_job(&[
            "apps".into(),
            "upgrade".into(),
            "--yes".into()
        ]));
        assert!(queue_job(&[
            "apps".into(),
            "install".into(),
            "--yes".into()
        ]));
        assert!(!queue_job(&[
            "apps".into(),
            "upgrade".into(),
            "--dry-run".into()
        ]));
    }
    #[test]
    fn windows_servicing_is_protected_even_for_checks() {
        let ctx = eframe::egui::Context::default();
        // Unsupported operation cannot launch a servicing tool, even in elevated CI.
        let job = Job::new(&ctx, vec!["maintenance".into(), "invalid".into()], false);
        job.stop();
        assert!(job.write);
        assert!(!job.cancel.load(Ordering::Relaxed));
        assert_eq!(job.progress(), None);
        assert!(
            job.rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn cancelled_export_cleans_only_its_inventory() {
        use std::fs;
        let dir = crate::overview::export_dir(
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        );
        fs::create_dir(&dir).unwrap();
        let other = dir.join("unrelated.txt");
        fs::write(&other, b"keep").unwrap();
        let inventory = dir.join("inventory.json");
        fs::write(&inventory, b"{}").unwrap();
        drop(ExportCleanup(dir.clone()));
        assert!(!inventory.exists());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        fs::remove_file(other).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn long_output_does_not_grow_indefinitely() {
        let out = drain(std::io::repeat(b'A').take(5_000_000));
        assert!(out.len() < 4_200_000 && out.contains("sınırlandı"));
    }
}
