//! Native Windows front end. Keep command execution and file IO off the message loop.
use crate::pages::{PAGES, arguments};
use std::{
    os::windows::process::CommandExt,
    process::Command,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const NAV: usize = 101;
const ACTION: usize = 110;
const DISPATCH: u32 = WM_APP + 1;
static WRITING: AtomicBool = AtomicBool::new(false);
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    // All UI state belongs to the message loop, including events sent synchronously by controls.
    unsafe {
        match msg {
            WM_GETMINMAXINFO => {
                let min = &mut (*(l as *mut MINMAXINFO)).ptMinTrackSize;
                let dpi = GetDpiForSystem() as i32;
                min.x = (780 * dpi / 96).min(GetSystemMetrics(SM_CXSCREEN));
                min.y = (490 * dpi / 96).min(GetSystemMetrics(SM_CYSCREEN));
                0
            }
            WM_COMMAND | WM_SIZE => {
                PostMessageW(hwnd, DISPATCH, w, msg as isize);
                0
            }
            WM_CLOSE if WRITING.load(Ordering::Relaxed) => {
                inform(
                    hwnd,
                    "İşlem sürüyor. Kapatmadan önce tamamlanmasını bekleyin.",
                );
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

fn inform(parent: HWND, msg: &str) {
    unsafe {
        MessageBoxW(
            parent,
            wide(msg).as_ptr(),
            wide("WinOpt").as_ptr(),
            MB_ICONINFORMATION,
        );
    }
}
fn set(h: HWND, s: &str) {
    unsafe {
        SetWindowTextW(h, wide(s).as_ptr());
    }
}
fn input(h: HWND) -> String {
    unsafe {
        let mut buf = vec![0; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn execute(args: &[String]) -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("winopt-cli.exe");
    let out = Command::new(exe)
        .args(args)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("winopt-cli.exe başlatılamadı. {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.stderr.is_empty() {
        text.push('\n');
        text.push_str(&String::from_utf8_lossy(&out.stderr))
    }
    if out.status.success() {
        Ok(text)
    } else {
        Err(text)
    }
}

struct Ui {
    hwnd: HWND,
    nav: HWND,
    title: HWND,
    hint: HWND,
    edit: HWND,
    actions: [HWND; 4],
    output: HWND,
    status: HWND,
    brand: HWND,
    page: usize,
    scale: i32,
    job: Option<Receiver<Result<String, String>>>,
    live: bool,
    chart: crate::chart::Chart,
}
impl Ui {
    fn layout(&mut self) {
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(self.hwnd, &mut rect);
            let s = self.scale;
            let width = rect.right * 96 / s;
            let height = rect.bottom * 96 / s;
            let nav = if width < 800 { 160 } else { 210 };
            let left = nav + 40;
            let space = (width - left - 20).max(240);
            let place = |h, x, y, w, ht| {
                MoveWindow(h, x * s / 96, y * s / 96, w * s / 96, ht * s / 96, 1);
            };
            place(self.brand, 18, 17, nav, 40);
            place(self.nav, 14, 68, nav, (height - 84).max(80));
            place(self.title, left, 17, space, 38);
            place(self.hint, left, 60, space, 48);
            let editable = PAGES[self.page]
                .actions
                .iter()
                .any(|(_, cmd)| cmd.contains('@'));
            let top = if editable { 152 } else { 108 };
            place(self.edit, left, 108, space, 280);
            ShowWindow(self.edit, if editable { SW_SHOW } else { SW_HIDE });
            for (i, b) in self.actions.iter().enumerate() {
                place(*b, left + (space / 4) * i as i32, top, space / 4 - 6, 36);
            }
            place(self.status, left, top + 48, space, 24);
            let available = (height - top - 98).max(44);
            let out_h = if self.page == 1 && available >= 315 {
                148
            } else {
                available
            };
            place(self.output, left, top + 80, space, out_h);
            self.chart.area = RECT {
                left: left * s / 96,
                top: (top + 90 + out_h) * s / 96,
                right: (left + space) * s / 96,
                bottom: (height - 10) * s / 96,
            };
            InvalidateRect(self.hwnd, null(), 1);
        }
    }
    fn select(&mut self, index: usize) {
        if self.job.is_some() && WRITING.load(Ordering::Relaxed) {
            return;
        }
        self.page = index;
        self.chart = Default::default();
        unsafe {
            SendMessageW(self.edit, CB_RESETCONTENT, 0, 0);
        }
        self.live = false;
        self.job = None;
        let p = &PAGES[index];
        set(self.title, p.name);
        set(self.hint, p.hint);
        set(self.edit, "");
        set(self.output, "");
        set(self.status, "Hazır");
        for (i, b) in self.actions.iter().enumerate() {
            unsafe {
                EnableWindow(*b, 1);
            }
            if let Some((name, _)) = p.actions.get(i) {
                set(*b, name);
                unsafe {
                    ShowWindow(*b, SW_SHOW);
                }
            } else {
                unsafe {
                    ShowWindow(*b, SW_HIDE);
                }
            }
        }
        self.layout();
        if (matches!(
            p.actions[0].1.split_whitespace().next(),
            Some(
                "list"
                    | "hardware"
                    | "monitor"
                    | "journals"
                    | "apps"
                    | "services"
                    | "startup"
                    | "drivers"
                    | "games"
                    | "security"
                    | "battery"
                    | "traffic"
            )
        ) || matches!(
            p.actions[0].1,
            "profiles list" | "profiles backups" | "debloat --profiles"
        )) && p.actions[0].1 != "apps upgrade"
        {
            self.start(0)
        }
    }
    fn start(&mut self, i: usize) {
        let Some(&(label, cmd)) = PAGES[self.page].actions.get(i) else {
            return;
        };
        if cmd == "stop" {
            self.live = false;
            set(self.status, "Duraklatıldı");
            return;
        }
        if self.job.is_some() {
            return;
        }
        let args = match arguments(cmd, &input(self.edit)) {
            Ok(a) => a,
            Err(e) => {
                set(self.status, &e);
                return;
            }
        };
        let write = args.iter().any(|a| a == "--yes");
        if write {
            let detail = match args[0].as_str() {
                "apps" => {
                    "WinGet paket ve kaynak sözleşmeleri kabul edilir. Yönetici onayı istenebilir."
                }
                "storage" | "debloat" => "Bu silme işlemi WinOpt ile geri alınamaz.",
                _ => "Bu işlem bilgisayarınızdaki ayarları değiştirecek.",
            };
            let confirm = format!(
                "{} • {label}\n\n{}\n\n{detail} Devam edilsin mi?",
                PAGES[self.page].name,
                args[..args.len() - 1].join(" ")
            );
            if unsafe {
                MessageBoxW(
                    self.hwnd,
                    wide(&confirm).as_ptr(),
                    wide("WinOpt").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            } != IDYES
            {
                return;
            }
        }
        WRITING.store(write, Ordering::Relaxed);
        unsafe {
            EnableWindow(self.nav, (!write) as i32);
        }
        self.live = cmd == "monitor";
        set(
            self.status,
            if self.live {
                "Canlı ölçüm sürüyor…"
            } else {
                "İşlem sürüyor…"
            },
        );
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(execute(&args));
        });
    }
    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        let result = match job.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("İşlem tamamlanamadı.".into()),
        };
        self.job = None;
        WRITING.store(false, Ordering::Relaxed);
        unsafe {
            EnableWindow(self.nav, 1);
        }
        let text = match result {
            Ok(t) => {
                set(
                    self.status,
                    if self.page == 1 && !self.live {
                        "Duraklatıldı"
                    } else {
                        "Tamamlandı"
                    },
                );
                t
            }
            Err(e) => {
                self.live = false;
                set(self.status, "İşlem başarısız");
                e
            }
        };
        if self.page == 1 {
            self.chart.append(&text);
            unsafe {
                InvalidateRect(self.hwnd, &self.chart.area, 0);
            }
        }
        if unsafe { SendMessageW(self.edit, CB_GETCOUNT, 0, 0) } == 0 {
            for line in text.lines() {
                let value = match PAGES[self.page].actions[0].1 {
                    cmd if cmd.starts_with("list --catalog") => line
                        .split_whitespace()
                        .skip_while(|s| !matches!(*s, "[G]" | "[O]" | "[D]"))
                        .nth(1),
                    "journals" | "profiles backups" => line
                        .rsplit_once(" • ")
                        .map(|(_, v)| v)
                        .filter(|p| p.ends_with(".json")),
                    "apps list --no-status" if line.starts_with("  ") => {
                        line.split_whitespace().next()
                    }
                    "profiles list" | "debloat --profiles" | "services" => {
                        line.split_once(" • ").map(|(v, _)| v.trim())
                    }
                    "startup --details" if line.starts_with("Name ") => {
                        line.split_once(':').map(|(_, v)| v.trim())
                    }
                    "games" => line.split_once(" • GPU:").map(|(v, _)| v.trim()),
                    _ => None,
                };
                if let Some(v) = value {
                    unsafe {
                        SendMessageW(self.edit, CB_ADDSTRING, 0, wide(v).as_ptr() as isize);
                    }
                }
            }
        }
        set(
            self.output,
            &text.replace("\r\n", "\n").replace('\n', "\r\n"),
        );
        if self.live {
            self.start(0)
        }
    }
}

pub fn run() {
    // All handles stay on the creating thread. Fonts outlive the controls using them.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let scale = GetDpiForSystem() as i32;
        let class = wide("WinOptRust");
        let instance = GetModuleHandleW(null());
        let icon = std::env::current_exe()
            .ok()
            .map(|exe| {
                let path = exe.with_file_name("WinOpt.ico");
                LoadImageW(
                    null_mut(),
                    wide(&path.to_string_lossy()).as_ptr(),
                    IMAGE_ICON,
                    0,
                    0,
                    LR_LOADFROMFILE | LR_DEFAULTSIZE,
                )
            })
            .unwrap_or(null_mut());
        let wc = WNDCLASSW {
            hIcon: icon,
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as _,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("WinOpt  •  Windows araçları").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            (1120 * scale / 96).min(GetSystemMetrics(SM_CXSCREEN)),
            (780 * scale / 96).min(GetSystemMetrics(SM_CYSCREEN) - 60),
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let font = |size: i32, weight, family: &str| {
            CreateFontW(
                -size * scale / 96,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide(family).as_ptr(),
            )
        };
        let regular = font(16, 400, "Segoe UI");
        let heading = font(26, 650, "Segoe UI");
        let mono = font(15, 400, "Consolas");
        let child = |class: &str, id: usize, style: u32, f: HFONT| {
            let h = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                hwnd,
                id as _,
                instance,
                null(),
            );
            SendMessageW(h, WM_SETFONT, f as usize, 1);
            h
        };
        let nav = child(
            "LISTBOX",
            NAV,
            LBS_NOTIFY as u32 | WS_VSCROLL | WS_TABSTOP | LBS_NOINTEGRALHEIGHT as u32,
            regular,
        );
        for p in PAGES {
            SendMessageW(nav, LB_ADDSTRING, 0, wide(p.name).as_ptr() as isize);
        }
        SendMessageW(nav, LB_SETCURSEL, 0, 0);
        let mut ui = Ui {
            hwnd,
            nav,
            title: child("STATIC", 1, 0, heading),
            brand: child("STATIC", 2, 0, heading),
            hint: child("STATIC", 3, 0, regular),
            status: child("STATIC", 4, 0, regular),
            edit: child(
                "COMBOBOX",
                5,
                WS_TABSTOP | (CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32 | WS_VSCROLL,
                regular,
            ),
            output: child(
                "EDIT",
                6,
                WS_BORDER
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | WS_HSCROLL
                    | (ES_MULTILINE | ES_READONLY | ES_AUTOHSCROLL | ES_AUTOVSCROLL) as u32,
                mono,
            ),
            actions: std::array::from_fn(|i| child("BUTTON", ACTION + i, WS_TABSTOP, regular)),
            job: None,
            page: 0,
            live: false,
            chart: Default::default(),
            scale,
        };
        set(ui.brand, "WinOpt");
        ui.select(0);
        ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, 1, 120, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_PAINT if msg.hwnd == hwnd && ui.page == 1 => ui.chart.paint(hwnd, regular),
                DISPATCH if msg.lParam == WM_SIZE as isize => ui.layout(),
                DISPATCH => {
                    let id = msg.wParam & 0xffff;
                    if id == NAV && msg.wParam >> 16 == LBN_SELCHANGE as usize {
                        let i = SendMessageW(nav, LB_GETCURSEL, 0, 0) as usize;
                        if i < PAGES.len() {
                            ui.select(i)
                        }
                    } else if (ACTION..ACTION + 4).contains(&id) && msg.wParam >> 16 == 0 {
                        ui.start(id - ACTION)
                    }
                }
                WM_TIMER if msg.hwnd == hwnd => ui.poll(),
                _ => {
                    if IsDialogMessageW(hwnd, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
        for f in [regular, heading, mono] {
            DeleteObject(f);
        }
        if !icon.is_null() {
            DestroyIcon(icon);
        }
    }
}
