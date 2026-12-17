//! A thread-local, demand-driven Win32 host. All geometry passed to the app is in DIPs.
use crate::{Canvas, Input, Renderer};
use std::{
    cell::{Cell, RefCell},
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
    size: (u32, u32, u32),
    warp: bool,
}
struct Host {
    frame: RefCell<Frame>,
    input: Cell<Input>,
    pressed: Cell<bool>,
    error: Cell<Option<Error>>,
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
    fn paint(&self, hwnd: HWND, dpi: u32) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut rect)?;
        }
        if rect.right <= 0 || rect.bottom <= 0 {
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
        let dimensions = (rect.right as u32, rect.bottom as u32, dpi);
        if *size != dimensions {
            *renderer = None;
            *size = dimensions;
        }
        let mut input = self.input.get();
        input.key = None;
        input.click = None;
        let mut event = self.input.replace(input);
        for retry in [false, true] {
            if renderer.is_none() {
                *renderer = Some(Renderer::new(hwnd, size.0, size.1, dpi as f32, *warp)?);
            }
            let result = renderer.as_mut().unwrap().frame(event, app.as_mut());
            if result.is_ok() || retry {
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
                WM_CLOSE | WM_DESTROY => PostQuitMessage(0),
                WM_ERASEBKGND => return Ok(LRESULT(1)),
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
                WM_CAPTURECHANGED => self.pressed.set(false),
                WM_SIZE | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
                | WM_KEYDOWN => {
                    match msg {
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
                            self.pressed.set(true);
                            let _ = SetCapture(hwnd);
                        }
                        WM_LBUTTONUP if self.pressed.replace(false) => {
                            let _ = ReleaseCapture();
                            input.click = Some(pointer(lp, dpi));
                        }
                        WM_KEYDOWN => {
                            input.key = Some(wp.0 as u32);
                            if wp.0 == VK_T.0 as usize && lp.0 & (1 << 30) == 0 {
                                input.dark = !input.dark;
                                title_theme(hwnd, input.dark);
                            }
                        }
                        _ => {}
                    }
                    self.input.set(input);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    if msg == WM_LBUTTONUP || msg == WM_KEYDOWN {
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
    let host = Host {
        frame: RefCell::new(Frame {
            app: Box::new(app),
            renderer: None,
            size: (0, 0, 0),
            warp: force_warp,
        }),
        input: Cell::new(Input {
            dark: true,
            ..Default::default()
        }),
        pressed: Cell::new(false),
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
            title_theme(hwnd, true);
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
    fn captured_pointer_coordinates_are_signed_and_scaled() {
        assert_eq!(pointer(LPARAM((30 << 16) | 0xfff1), 144), [-10., 20.]);
    }
}
