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
fn timeout_seconds(command: &str) -> u64 {
    match command {
        "sensor-data" => 20,
        "overview" | "analysis" => 90,
        _ => 900,
    }
}
struct ChildSpec {
    write: bool,
    queue: bool,
    dns: bool,
    scan: bool,
    input: Option<String>,
    limit: Duration,
    nonce: Option<u128>,
}
fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now();
    while !done() && deadline.elapsed() < limit {
        thread::sleep(Duration::from_millis(5));
    }
}
fn join_if_finished<T>(handle: thread::JoinHandle<T>) {
    if handle.is_finished() {
        let _ = handle.join();
    }
}
fn run_child(
    mut cmd: Command,
    cancel: &AtomicBool,
    progress: &Arc<AtomicU8>,
    spec: ChildSpec,
) -> Report {
    let mut child = cmd
        .creation_flags(0x08000000)
        .stdin(if spec.queue || spec.input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("WinOpt motoru açılamadı. {e}"))?;
    let _export = spec
        .nonce
        .map(|n| ExportCleanup(crate::overview::export_dir(child.id(), n)));
    let group = if spec.write {
        None
    } else {
        ProcessGroup::attach(&child)
    };
    let Some(stdout) = child.stdout.take() else {
        if !spec.write {
            drop(group);
            let _ = child.kill();
        }
        let _ = child.wait();
        return Err("Çıktı kanalı yok".into());
    };
    let Some(stderr) = child.stderr.take() else {
        if !spec.write {
            drop(group);
            let _ = child.kill();
        }
        let _ = child.wait();
        return Err("Hata kanalı yok".into());
    };
    let scan = spec.scan;
    let out = thread::spawn(move || {
        if scan {
            drain_limit(stdout, 64)
        } else {
            drain(stdout)
        }
    });
    let progress = Arc::clone(progress);
    let queue_or_dns = spec.queue || spec.dns;
    let err = thread::spawn(move || {
        if queue_or_dns {
            queue_log(stderr, &progress)
        } else {
            drain(stderr)
        }
    });
    let input_writer = spec.input.and_then(|input| {
        child.stdin.take().map(|mut pipe| {
            thread::spawn(move || {
                use std::io::Write;
                let _ = pipe.write_all(input.as_bytes());
            })
        })
    });
    let start = Instant::now();
    let status = loop {
        if spec.queue
            && cancel.load(Ordering::Relaxed)
            && let Some(mut pipe) = child.stdin.take()
        {
            use std::io::Write;
            let _ = pipe.write_all(&[1]);
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        let cancelled = cancel.load(Ordering::Relaxed);
        if !spec.write && (cancelled || start.elapsed() >= spec.limit) {
            drop(child.stdin.take());
            let _ = child.kill();
            drop(group);
            let _ = child.wait();
            wait_for(Duration::from_millis(250), || {
                out.is_finished()
                    && err.is_finished()
                    && input_writer
                        .as_ref()
                        .is_none_or(thread::JoinHandle::is_finished)
            });
            join_if_finished(out);
            join_if_finished(err);
            if let Some(writer) = input_writer {
                join_if_finished(writer);
            }
            return Err(if cancelled {
                "Tarama durduruldu."
            } else {
                "Süre doldu. Yeniden deneyin."
            }
            .into());
        }
        thread::sleep(Duration::from_millis(50))
    };
    drop(group);
    if let Some(writer) = input_writer {
        wait_for(Duration::from_millis(250), || writer.is_finished());
        join_if_finished(writer);
    }
    let mut s = out.join().map_err(|_| "Çıktı okunamadı")?;
    let e = err.join().map_err(|_| "Hata iletisi okunamadı")?;
    if !e.is_empty() {
        if !s.is_empty() {
            s.push('\n');
        }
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
fn execute(
    mut args: Vec<String>,
    cancel: &AtomicBool,
    write: bool,
    progress: Arc<AtomicU8>,
) -> Report {
    let Some(cmd_name) = args.first().map(String::as_str) else {
        return Err("Komut eksik.".into());
    };
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("winopt-cli.exe");
    let queue = write && queue_job(&args);
    let storage = cmd_name == "storage";
    let scan = storage && args.iter().any(|s| s == "--json");
    let dns = cmd_name == "bench" && args.iter().any(|s| s == "--json");
    let limit = Duration::from_secs(timeout_seconds(cmd_name));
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
    cmd.args(&args);
    run_child(
        cmd,
        cancel,
        &progress,
        ChildSpec {
            write,
            queue,
            dns,
            scan,
            input,
            limit,
            nonce: token,
        },
    )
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
    pub fn new(ctx: &egui::Context, args: Vec<String>, write: bool) -> Self {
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
    pub fn save_text(ctx: &egui::Context, path: String, body: String) -> Self {
        Self::save_report(ctx, path, body, "frames", "txt")
    }
    pub fn save_network(ctx: &egui::Context, path: String, body: String) -> Self {
        Self::save_report(ctx, path, body, "traffic", "json")
    }
    fn save_report(
        ctx: &egui::Context,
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
        ctx: &egui::Context,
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
        // On resource exhaustion, a disconnected channel reports the failure
        // to poll() instead of thread::spawn panicking on the UI thread.
        let _ = thread::Builder::new()
            .name("winopt-worker".into())
            .spawn(move || {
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
            // Stop can arrive after the CLI has exited but before the next UI frame.
            Ok(_)
                if !self.write
                    && self.stopping()
                    && self.args.first().is_some_and(|s| s == "analysis") =>
            {
                Some(Err("Tarama durduruldu.".into()))
            }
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
    fn stop_discards_an_already_queued_analysis_result() {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok("old profile".to_string())).unwrap();
        let job = Job {
            args: vec!["analysis".into(), "auto".into(), "--json".into()],
            write: false,
            start: Instant::now(),
            progress: Arc::new(AtomicU8::new(255)),
            cancel: Arc::new(AtomicBool::new(false)),
            rx,
        };
        job.stop();
        assert_eq!(job.poll(), Some(Err("Tarama durduruldu.".into())));
        assert!(job.poll().is_none());
    }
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
        let ctx = egui::Context::default();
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
    #[test]
    #[ignore = "requires WINOPT_STRESS_CLI pointing to a packaged WinOpt CLI"]
    fn packaged_analysis_cancellation_cycles() {
        let cli = std::env::var_os("WINOPT_STRESS_CLI")
            .expect("Set WINOPT_STRESS_CLI to the packaged CLI");
        let mut stopped = 0;
        for i in 0..50 {
            let purpose = ["auto", "oyun", "gelistirici", "gizlilik"][i % 4];
            for cancel in [true, false] {
                let mut cmd = Command::new(&cli);
                cmd.args(["analysis", purpose]);
                if cancel || i % 9 == 0 {
                    cmd.arg("--json");
                } else {
                    cmd.args(["--brief", "--json"]);
                }
                let result = run_child(
                    cmd,
                    &AtomicBool::new(cancel),
                    &Arc::new(AtomicU8::new(255)),
                    ChildSpec {
                        write: false,
                        queue: false,
                        dns: false,
                        scan: false,
                        input: None,
                        limit: Duration::from_secs(30),
                        nonce: None,
                    },
                );
                if cancel && matches!(&result,Err(e) if e=="Tarama durduruldu.") {
                    stopped += 1;
                    continue;
                }
                let report: crate::advice::Advice = serde_json::from_str(&result.unwrap()).unwrap();
                assert_eq!(report.purpose, purpose);
                assert!(!report.reason.is_empty());
                assert_eq!(report.skipped, report.skipped_admin + report.skipped_risk);
                let preset = crate::presets::PRESETS
                    .iter()
                    .find(|p| p.key == report.key)
                    .unwrap();
                assert_eq!(
                    report.active
                        + report.pending.len()
                        + report.failed
                        + report.skipped
                        + report.unsupported,
                    preset.ids.len()
                );
            }
        }
        assert_eq!(stopped, 50);
    }
    #[test]
    fn empty_args_and_timeouts_fail_cleanly_without_panicking() {
        let cancel = AtomicBool::new(false);
        let progress = Arc::new(AtomicU8::new(255));
        assert_eq!(
            execute(vec![], &cancel, false, progress.clone()),
            Err("Komut eksik.".into())
        );
        assert_eq!(timeout_seconds("sensor-data"), 20);
        assert_eq!(timeout_seconds("overview"), 90);
        assert_eq!(timeout_seconds("analysis"), 90);
        assert_eq!(timeout_seconds("profiles"), 900);

        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let ping = std::path::PathBuf::from(system).join(r"System32\PING.EXE");
        let mut cmd = Command::new(&ping);
        cmd.args(["127.0.0.1", "-n", "10"]);
        let timeout_err = run_child(
            cmd,
            &cancel,
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_millis(120),
                nonce: None,
            },
        )
        .unwrap_err();
        assert_eq!(timeout_err, "Süre doldu. Yeniden deneyin.");

        let cancelled = AtomicBool::new(true);
        let mut cmd = Command::new(&ping);
        cmd.args(["127.0.0.1", "-n", "10"]);
        let cancel_err = run_child(
            cmd,
            &cancelled,
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_secs(5),
                nonce: None,
            },
        )
        .unwrap_err();
        assert_eq!(cancel_err, "Tarama durduruldu.");
    }
    #[test]
    fn non_zero_exit_and_write_protection_behave_correctly() {
        let cancel = AtomicBool::new(true);
        let progress = Arc::new(AtomicU8::new(255));
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let cmd_exe = std::path::PathBuf::from(&system).join(r"System32\cmd.exe");

        let mut fail_empty = Command::new(&cmd_exe);
        fail_empty.args(["/d", "/c", "exit", "7"]);
        let err = run_child(
            fail_empty,
            &AtomicBool::new(false),
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_secs(5),
                nonce: None,
            },
        )
        .unwrap_err();
        assert!(
            err.starts_with("İşlem başarısız.") && err.contains('7'),
            "{err}"
        );

        let mut fail_msg = Command::new(&cmd_exe);
        fail_msg.args(["/d", "/c", "echo hata-mesaji 1>&2 & exit 5"]);
        let err_msg = run_child(
            fail_msg,
            &AtomicBool::new(false),
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_secs(5),
                nonce: None,
            },
        )
        .unwrap_err();
        assert!(
            !err_msg.starts_with('\n') && err_msg.contains("hata-mesaji"),
            "{err_msg:?}"
        );

        let mut write_cmd = Command::new(&cmd_exe);
        write_cmd.args(["/d", "/c", "ping 127.0.0.1 -n 2 >nul & echo tamam"]);
        let out = run_child(
            write_cmd,
            &cancel,
            &progress,
            ChildSpec {
                write: true,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_millis(20),
                nonce: None,
            },
        )
        .unwrap();
        assert!(out.contains("tamam"), "{out:?}");
    }
    #[test]
    fn large_stdin_with_stderr_and_bounded_join_do_not_deadlock() {
        let cancel = AtomicBool::new(false);
        let progress = Arc::new(AtomicU8::new(255));
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let cmd_exe = std::path::PathBuf::from(&system).join(r"System32\cmd.exe");

        let mut cmd = Command::new(&cmd_exe);
        cmd.args([
            "/d",
            "/c",
            "for /l %i in (1,1,600) do @echo stderr-line-%i 1>&2",
        ]);
        let start = Instant::now();
        let out = run_child(
            cmd,
            &cancel,
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: Some("x,".repeat(12_000)),
                limit: Duration::from_secs(5),
                nonce: None,
            },
        )
        .unwrap();
        assert!(out.contains("stderr-line-600") && start.elapsed() < Duration::from_secs(4));

        let mut slow_grandchild = Command::new(&cmd_exe);
        slow_grandchild.args(["/d", "/c", "ping 127.0.0.1 -n 10"]);
        let kill_start = Instant::now();
        let timeout_err = run_child(
            slow_grandchild,
            &cancel,
            &progress,
            ChildSpec {
                write: false,
                queue: false,
                dns: false,
                scan: false,
                input: None,
                limit: Duration::from_millis(120),
                nonce: None,
            },
        )
        .unwrap_err();
        assert_eq!(timeout_err, "Süre doldu. Yeniden deneyin.");
        assert!(kill_start.elapsed() < Duration::from_secs(3));

        let wait_start = Instant::now();
        let sleeper = thread::spawn(|| thread::sleep(Duration::from_millis(400)));
        wait_for(Duration::from_millis(40), || sleeper.is_finished());
        assert!(wait_start.elapsed() < Duration::from_millis(250));
        let _ = sleeper.join();
    }
}
