//! A thread-local, demand-driven Win32 host. All geometry passed to the app is in DIPs.
use crate::{Canvas, Input, Renderer};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::{Error, HSTRING, Result},
};

type Draw = dyn FnMut(&mut Canvas, Input);
struct Frame {
    app: Box<Draw>,
    renderer: Option<Renderer>,
    size: Dimensions,
    warp: bool,
}
struct Host {
    frame: RefCell<Frame>,
    sizing: Cell<bool>,
    input: Cell<Input>,
    pending: RefCell<VecDeque<Input>>,
    timer: Cell<Option<std::time::Instant>>,
    error: Cell<Option<Error>>,
}

const FRAME_TIMER: usize = 130;

type Dimensions = (u32, u32, u32);

fn surface_size(sizing: bool, active: Option<Dimensions>, client: Dimensions) -> Dimensions {
    // During the modal resize loop DXGI can stretch the existing surface.
    // The first paint and device recovery still need a valid client size.
    if sizing {
        active.unwrap_or(client)
    } else {
        client
    }
}

fn reduced_motion() -> bool {
    let mut enabled = 1i32;
    // SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
        .is_ok()
            && enabled == 0
    }
}

fn release(input: &mut Input, pos: [f32; 2]) -> Option<Input> {
    input.pointer = Some(pos);
    let origin = input.press_origin.take()?;
    Some(Input {
        press_origin: Some(origin),
        click: Some(pos),
        ..*input
    })
}

fn size(w: i32, h: i32, dpi: u32) -> Result<(i32, i32)> {
    let px = |n: i32| (n * dpi as i32 + 48) / 96;
    let mut rect = RECT {
        right: px(w),
        bottom: px(h),
        ..Default::default()
    };
    unsafe {
        AdjustWindowRectExForDpi(
            &mut rect,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE::default(),
            dpi,
        )?;
    }
    Ok((rect.right - rect.left, rect.bottom - rect.top))
}

fn pointer(lp: LPARAM, dpi: u32) -> [f32; 2] {
    let scale = 96. / dpi as f32;
    [
        lp.0 as i16 as f32 * scale,
        (lp.0 >> 16) as i16 as f32 * scale,
    ]
}

fn title_theme(hwnd: HWND, dark: bool) {
    let flag = i32::from(dark);
    // Older Windows builds can leave the system theme in place.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const flag).cast(),
            4,
        );
    }
}

impl Host {
    fn schedule(&self, hwnd: HWND, delay: Option<u32>) {
        let deadline =
            delay.map(|ms| std::time::Instant::now() + std::time::Duration::from_millis(ms as u64));
        if self
            .timer
            .get()
            .zip(deadline)
            .is_some_and(|(old, new)| old <= new)
        {
            return;
        }
        unsafe {
            if self.timer.take().is_some() {
                let _ = KillTimer(Some(hwnd), FRAME_TIMER);
            }
            if let Some(ms) = delay
                && SetTimer(Some(hwnd), FRAME_TIMER, ms, None) != 0
            {
                self.timer.set(deadline);
            }
        }
    }
    fn paint(&self, hwnd: HWND, dpi: u32) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut rect)?;
        }
        if rect.right <= 0 || rect.bottom <= 0 || unsafe { IsIconic(hwnd).as_bool() } {
            self.schedule(hwnd, None);
            return Ok(());
        }
        // A DXGI call can dispatch nested window messages on this same thread.
        let Ok(mut state) = self.frame.try_borrow_mut() else {
            return Ok(());
        };
        let Frame {
            renderer,
            app,
            size,
            warp,
        } = &mut *state;
        let client = (rect.right as u32, rect.bottom as u32, dpi);
        let sizing = self.sizing.get();
        let dimensions = surface_size(sizing, renderer.as_ref().map(|_| *size), client);
        if *size != dimensions {
            *renderer = None;
        }
        let input = self.input.get();
        let mut event = self.pending.borrow_mut().pop_front().unwrap_or(input);
        for retry in [false, true] {
            if renderer.is_none() {
                *size = client;
                *renderer = Some(Renderer::new(hwnd, size.0, size.1, dpi as f32, *warp)?);
            }
            let device = renderer.as_mut().unwrap();
            let result = device.frame(event, app.as_mut());
            if result.is_ok() {
                self.schedule(hwnd, device.canvas.delay(event.reduced_motion));
                // Nested DXGI dispatch may have consumed a WM_PAINT while borrowed.
                if !self.pending.borrow().is_empty() || (sizing && !self.sizing.get()) {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return Ok(());
            }
            if retry {
                return result;
            }
            // Recreate the entire device chain once. Never repeat a click or key.
            *renderer = None;
            *warp = true;
            event = input;
        }
        unreachable!()
    }

    fn message(&self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Result<LRESULT> {
        // SAFETY: HWND and message-specific pointers are live during this callback.
        unsafe {
            let dpi = GetDpiForWindow(hwnd).max(1);
            let mut input = self.input.get();
            match msg {
                WM_CLOSE | WM_DESTROY => {
                    self.schedule(hwnd, None);
                    PostQuitMessage(0);
                }
                WM_TIMER if wp.0 == FRAME_TIMER => {
                    if self.timer.get().is_some() {
                        self.schedule(hwnd, None);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                WM_ERASEBKGND => return Ok(LRESULT(1)),
                WM_ENTERSIZEMOVE => self.sizing.set(true),
                WM_EXITSIZEMOVE => {
                    self.sizing.set(false);
                    // Read the final client rectangle and DPI at paint time.
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                WM_SIZE if self.sizing.get() && wp.0 != SIZE_MINIMIZED as usize => {
                    // Don't request a new frame for every drag step. Timers, OS
                    // exposure paints and input still run their usual paths.
                }
                WM_GETMINMAXINFO => {
                    let (x, y) = size(760, 500, dpi)?;
                    (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y };
                }
                WM_DPICHANGED => {
                    let r = *(lp.0 as *const RECT);
                    SetWindowPos(
                        hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    )?;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                    self.paint(hwnd, dpi)?;
                }
                WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
                    if input.press_origin.take().is_some() {
                        self.input.set(input);
                        if GetCapture() == hwnd {
                            let _ = ReleaseCapture();
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    return Ok(DefWindowProcW(hwnd, msg, wp, lp));
                }
                WM_SIZE | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
                | WM_KEYDOWN | WM_MOUSEWHEEL | WM_SETTINGCHANGE => {
                    let mut event = None;
                    input.shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    match msg {
                        WM_SIZE if wp.0 == SIZE_MINIMIZED as usize => self.schedule(hwnd, None),
                        WM_SETTINGCHANGE => input.reduced_motion = reduced_motion(),
                        WM_MOUSEMOVE => {
                            if input.pointer.is_none() {
                                let mut track = TRACKMOUSEEVENT {
                                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    ..Default::default()
                                };
                                let _ = TrackMouseEvent(&mut track);
                            }
                            let pos = Some(pointer(lp, dpi));
                            if input.pointer == pos {
                                return Ok(LRESULT(0));
                            }
                            input.pointer = pos;
                        }
                        WM_MOUSELEAVE => input.pointer = None,
                        WM_LBUTTONDOWN => {
                            let _ = SetCapture(hwnd);
                            input.pointer = Some(pointer(lp, dpi));
                            input.press_origin = input.pointer;
                        }
                        WM_LBUTTONUP => {
                            event = release(&mut input, pointer(lp, dpi));
                            self.input.set(input);
                            if GetCapture() == hwnd {
                                let _ = ReleaseCapture();
                            }
                        }
                        WM_MOUSEWHEEL => {
                            event = Some(Input {
                                wheel: (wp.0 >> 16) as i16 as f32 / 120.,
                                ..input
                            });
                        }
                        WM_KEYDOWN => {
                            if lp.0 & (1 << 30) != 0
                                && matches!(
                                    VIRTUAL_KEY(wp.0 as u16),
                                    VK_SPACE | VK_RETURN | VK_T | VK_F5
                                )
                            {
                                return Ok(LRESULT(0));
                            }
                            if wp.0 == VK_T.0 as usize && lp.0 & (1 << 30) == 0 {
                                input.dark = !input.dark;
                                title_theme(hwnd, input.dark);
                            }
                            event = Some(Input {
                                key: Some(wp.0 as u32),
                                ..input
                            });
                        }
                        _ => {}
                    }
                    self.input.set(input);
                    if let Some(event) = event {
                        self.pending.borrow_mut().push_back(event);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    if event.is_some() {
                        let _ = UpdateWindow(hwnd);
                    }
                }
                _ => return Ok(DefWindowProcW(hwnd, msg, wp, lp)),
            }
        }
        Ok(LRESULT(0))
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // The host is installed after creation and detached before run returns.
    let Some(host) = (unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Host).as_ref() })
    else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    let result = catch_unwind(AssertUnwindSafe(|| host.message(hwnd, msg, wp, lp)));
    let error = match result {
        Ok(Ok(ret)) => return ret,
        Ok(Err(e)) => e,
        Err(_) => Error::new(E_FAIL, "WinOpt UI çizim hatası"),
    };
    host.error.set(Some(error));
    unsafe { PostQuitMessage(1) };
    LRESULT(0)
}

/// Block until the window closes. T switches between dark and light themes.
pub fn run(
    title: &str,
    force_warp: bool,
    app: impl FnMut(&mut Canvas, Input) + 'static,
) -> Result<()> {
    run_with_theme(title, force_warp, true, app)
}
pub fn run_with_theme(
    title: &str,
    force_warp: bool,
    dark: bool,
    app: impl FnMut(&mut Canvas, Input) + 'static,
) -> Result<()> {
    let host = Host {
        sizing: Cell::new(false),
        frame: RefCell::new(Frame {
            app: Box::new(app),
            renderer: None,
            size: (0, 0, 0),
            warp: force_warp,
        }),
        input: Cell::new(Input {
            dark,
            reduced_motion: reduced_motion(),
            ..Default::default()
        }),
        pending: RefCell::default(),
        timer: Cell::new(None),
        error: Cell::new(None),
    };
    unsafe {
        let prev = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if prev.0.is_null() {
            return Err(Error::from_thread());
        }
        let result = run_window(title, &host);
        let _ = SetThreadDpiAwarenessContext(prev);
        result
    }
}

fn run_window(title: &str, host: &Host) -> Result<()> {
    let class = HSTRING::from(format!("WinOptUI-{:p}", host));
    let title = HSTRING::from(title);
    unsafe {
        let module = HINSTANCE(GetModuleHandleW(None)?.0);
        let (w, h) = size(1024, 680, GetDpiForSystem())?;
        let wc = WNDCLASSW {
            hInstance: module,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpfnWndProc: Some(wndproc),
            lpszClassName: windows::core::PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        let result = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            &class,
            &title,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            None,
            None,
            Some(module),
            None,
        )
        .and_then(|hwnd| {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, host as *const Host as isize);
            title_theme(hwnd, host.input.get().dark);
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let mut msg = MSG::default();
            let result = loop {
                match GetMessageW(&mut msg, None, 0, 0).0 {
                    -1 => break Err(Error::from_thread()),
                    0 => break host.error.take().map_or(Ok(()), Err),
                    _ => {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            };
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            host.frame.borrow_mut().renderer = None;
            let _ = DestroyWindow(hwnd);
            result
        });
        let _ = UnregisterClassW(&class, Some(module));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_drag_keeps_surface_until_exit_and_applies_final_dpi_once() {
        let original = (1024, 680, 96);
        let final_size = (1720, 990, 144);
        let mut active = original;
        let mut changes = 0;
        for (sizing, client) in [
            (true, (1040, 700, 96)),
            (true, (1590, 1060, 144)),
            (true, final_size),
            (false, final_size),
            (false, final_size),
        ] {
            let next = surface_size(sizing, Some(active), client);
            changes += usize::from(next != active);
            active = next;
            if sizing {
                assert_eq!(active, original);
            }
        }
        assert_eq!(active, final_size);
        assert_eq!(changes, 1);
    }

    #[test]
    fn first_paint_and_noninteractive_resize_use_client_dimensions() {
        let client = (920, 620, 120);
        assert_eq!(surface_size(true, None, client), client);
        assert_eq!(surface_size(false, Some((800, 500, 96)), client), client);
    }

    #[test]
    fn captured_pointer_coordinates_are_signed_and_scaled() {
        assert_eq!(pointer(LPARAM((30 << 16) | 0xfff1), 144), [-10., 20.]);
    }

    #[test]
    fn release_preserves_origin_only_for_one_click() {
        let mut input = Input {
            press_origin: Some([2., 5.]),
            ..Default::default()
        };
        let click = release(&mut input, [20., 50.]).unwrap();
        assert_eq!(click.press_origin, Some([2., 5.]));
        assert_eq!(click.click, Some([20., 50.]));
        assert!(input.click.is_none() && input.press_origin.is_none());
        assert!(release(&mut input, [2., 5.]).is_none());
    }
}
