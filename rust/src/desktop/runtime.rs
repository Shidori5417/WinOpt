//! One Windows event loop and HWND for both the dashboard and all tool pages.
use super::{App, SessionLog};
use crate::ui_preview::Quick;
use egui::{Context, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId, ViewportInfo};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowId},
};
use winopt_ui::{Input, Painter, Renderer};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Target = (usize, Option<&'static str>);

pub(super) fn run(
    viewport: ViewportBuilder,
    resume: Option<String>,
    target: Option<Target>,
    log: SessionLog,
    compact: bool,
    warp: bool,
) -> Result<()> {
    let events = EventLoop::<Instant>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let ctx = Context::default();
    ctx.set_request_repaint_callback(move |r| {
        if let Some(at) = Instant::now().checked_add(r.delay) {
            let _ = proxy.send_event(at);
        }
    });
    let mut host = Host {
        ctx,
        viewport,
        resume,
        target,
        log,
        compact,
        warp,
        live: None,
        error: None,
    };
    events.run_app(&mut host)?;
    if let Some(e) = host.error {
        return Err(e);
    }
    Ok(())
}

struct Host {
    ctx: Context,
    viewport: ViewportBuilder,
    resume: Option<String>,
    target: Option<Target>,
    log: SessionLog,
    compact: bool,
    warp: bool,
    live: Option<Box<Live>>,
    error: Option<Box<dyn std::error::Error>>,
}
struct Dashboard {
    renderer: Option<Renderer>,
    dimensions: (u32, u32, f32),
    quick: Quick,
    input: Input,
    pending: std::collections::VecDeque<Input>,
}
struct Live {
    app: Box<App>,
    painter: Painter,
    dashboard: Option<Box<Dashboard>>,
    state: egui_winit::State,
    info: ViewportInfo,
    window: Window,
    deadline: Option<Instant>,
    closing: bool,
    warp: bool,
}
impl Host {
    fn start(&mut self, el: &ActiveEventLoop) -> Result<()> {
        let ctx = &self.ctx;
        let window =
            egui_winit::create_window(ctx, el, &self.viewport.clone().with_visible(false))?;
        if let Some(m) = window.current_monitor() {
            let size = m.size();
            let frame = window.outer_size();
            let pos = m.position();
            window.set_outer_position(winit::dpi::PhysicalPosition::new(
                pos.x + (size.width.saturating_sub(frame.width) / 2) as i32,
                pos.y + (size.height.saturating_sub(frame.height) / 2) as i32,
            ));
        }
        let state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(8192),
        );
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, ctx, &window, true);
        let mut app = Box::new(if self.target.is_some() || self.compact {
            App::start_desktop(ctx, self.resume.take(), self.log.clone(), false)
        } else {
            App::new_with_log(ctx, self.resume.take(), self.log.clone())
        });
        if let Some((page, preset)) = self.target {
            app.open(page);
            if let Some(key) = preset {
                app.states[22].load_preset(key)
            }
        }
        let mut live = Box::new(Live {
            app,
            painter: Painter::default(),
            dashboard: None,
            state,
            info,
            window,
            deadline: None,
            closing: false,
            warp: self.warp,
        });
        if self.compact {
            live.toggle()
        }
        live.window.set_visible(true);
        live.window.request_redraw();
        self.live = Some(live);
        Ok(())
    }
}
impl ApplicationHandler<Instant> for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.live.is_none()
            && let Err(e) = self.start(el)
        {
            self.error = Some(e);
            el.exit()
        }
    }
    fn user_event(&mut self, _: &ActiveEventLoop, at: Instant) {
        if let Some(l) = &mut self.live
            && l.dashboard.is_none()
        {
            l.schedule(at)
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::Wait);
        if let Some(l) = &mut self.live
            && let Some(at) = l.deadline
        {
            if at <= Instant::now() {
                l.deadline = None;
                l.window.request_redraw()
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(at))
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(l) = &mut self.live else { return };
        if id != l.window.id() {
            return;
        }
        if matches!(event, WindowEvent::Destroyed) {
            el.exit();
            return;
        }
        if let WindowEvent::KeyboardInput { event: k, .. } = &event
            && (k.physical_key == PhysicalKey::Code(KeyCode::F12)
                || (l.dashboard.is_some() && k.physical_key == PhysicalKey::Code(KeyCode::Escape)))
            && k.state.is_pressed()
            && !k.repeat
        {
            l.toggle();
            return;
        }
        if matches!(event, WindowEvent::CloseRequested) {
            l.closing = true;
        }
        if matches!(event, WindowEvent::RedrawRequested) || l.closing {
            match l.paint(&self.ctx) {
                Ok(true) => el.exit(),
                Ok(false) => (),
                Err(e) => {
                    self.error = Some(e);
                    el.exit()
                }
            }
        } else if let Some(d) = &mut l.dashboard {
            let dark = d.input.dark;
            if d.event(&event, l.window.scale_factor() as f32) {
                if d.input.dark != dark {
                    l.window.set_theme(Some(if d.input.dark {
                        winit::window::Theme::Dark
                    } else {
                        winit::window::Theme::Light
                    }));
                }
                l.window.request_redraw()
            }
        } else if l.state.on_window_event(&l.window, &event).repaint {
            l.window.request_redraw()
        }
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(mut live) = self.live.take() {
            live.app.on_exit();
        }
    }
}
impl Live {
    fn schedule(&mut self, at: Instant) {
        self.deadline = Some(self.deadline.map_or(at, |old| old.min(at)))
    }
    fn toggle(&mut self) {
        if self.app.task.is_some()
            || self.app.after.is_some()
            || self.app.access.is_some()
            || self.app.pending.is_some()
            || self.app.elevating
        {
            self.app.notice = "Hızlı görünüme geçmeden önce işlemi tamamlayın.".into();
        } else if self.dashboard.take().is_some() {
            if self.app.page == 0 {
                self.app.overview.enter();
            }
            self.window.set_decorations(false);
            self.window.set_theme(None);
            self.window.set_title("WinOpt");
            self.state.egui_input_mut().modifiers = Default::default();
            self.state.egui_input_mut().events.clear();
        } else {
            self.app.overview.cancel();
            self.app.net.suspend();
            self.app.suspended = true;
            self.painter.release();
            self.window.set_theme(Some(if self.app.settings.light {
                winit::window::Theme::Light
            } else {
                winit::window::Theme::Dark
            }));
            self.window.set_decorations(true);
            self.window.set_title("WinOpt · Hızlı görünüm (F12)");
            self.window.set_cursor(winit::window::CursorIcon::Default);
            self.dashboard = Some(Box::new(Dashboard {
                renderer: None,
                dimensions: (0, 0, 0.),
                pending: Default::default(),
                quick: Quick::new(self.app.effective_low_power()),
                input: Input {
                    dark: !self.app.settings.light,
                    reduced_motion: self.app.effective_reduced_motion(),
                    ..Default::default()
                },
            }));
        }
        self.window.request_redraw()
    }
    fn paint(&mut self, ctx: &Context) -> Result<bool> {
        self.deadline = None;
        let size = self.window.inner_size();
        let zero = size.width == 0 || size.height == 0 || self.window.is_minimized() == Some(true);
        if zero && !self.closing {
            self.app.suspended = true;
            return Ok(false);
        }
        let RawWindowHandle::Win32(handle) = self.window.window_handle()?.as_raw() else {
            return Err("Windows penceresi bulunamadı".into());
        };
        let hwnd = HWND(handle.hwnd.get() as _);
        if let Some(d) = &mut self.dashboard {
            if self.closing {
                self.app
                    .session_log
                    .record(self.app.page, super::SessionEvent::CloseRequested);
                return Ok(true);
            }
            let scale = self.window.scale_factor() as f32;
            let dims = (size.width, size.height, scale);
            if d.dimensions != dims {
                d.renderer = d.renderer.take().and_then(|renderer| {
                    renderer.resize(size.width, size.height, scale * 96.).ok()
                });
                d.dimensions = dims;
            }
            if d.renderer.is_none() {
                d.renderer = Some(Renderer::new(
                    hwnd,
                    size.width,
                    size.height,
                    scale * 96.,
                    self.warp,
                )?)
            }
            let mut target = None;
            let mut delay = None;
            self.app.motion.refresh_if_needed(ctx);
            let mut input = d.pending.pop_front().unwrap_or(d.input);
            input.reduced_motion = self.app.effective_reduced_motion();
            if !d.pending.is_empty() {
                self.window.request_redraw()
            }
            let draw_result = d
                .renderer
                .as_mut()
                .ok_or("Çizim aygıtı hazır değil")?
                .frame(input, &mut |canvas, i| {
                    target = d.quick.draw(canvas, i);
                    delay = canvas.delay(i.reduced_motion);
                });
            if draw_result.is_err() {
                d.renderer = None;
                // Redraw on WARP without dispatching the same input twice.
                let mut renderer = Renderer::new(hwnd, size.width, size.height, scale * 96., true)?;
                renderer.frame(
                    Input {
                        key: None,
                        click: None,
                        wheel: 0.,
                        ..input
                    },
                    &mut |canvas, i| {
                        let _ = d.quick.draw(canvas, i);
                        delay = canvas.delay(i.reduced_motion);
                    },
                )?;
                d.renderer = Some(renderer);
            }
            if input.click.is_some() {
                self.window.request_redraw()
            }
            if let Some((page, key)) = target {
                self.toggle();
                self.app.open(page);
                if let Some(preset) = key {
                    self.app.states[22].load_preset(&preset);
                }
            } else if let Some(ms) = delay {
                self.schedule(Instant::now() + Duration::from_millis(ms as u64))
            }
            return Ok(false);
        }
        egui_winit::update_viewport_info(&mut self.info, ctx, &self.window, false);
        let closing = std::mem::take(&mut self.closing);
        if closing {
            self.info.events.push(ViewportEvent::Close)
        }
        let mut input = self.state.take_egui_input(&self.window);
        input.viewports.insert(ViewportId::ROOT, self.info.take());
        let mut output = ctx.run(input, |ctx| self.app.update(ctx));
        self.state
            .handle_platform_output(&self.window, output.platform_output);
        let root = output
            .viewport_output
            .remove(&ViewportId::ROOT)
            .ok_or("Pencere çıktısı eksik")?;
        if closing
            && !root
                .commands
                .iter()
                .any(|c| matches!(c, ViewportCommand::CancelClose))
        {
            return Ok(true);
        }
        if let Some(at) = Instant::now().checked_add(root.repaint_delay) {
            self.schedule(at)
        }
        let mut actions = vec![];
        egui_winit::process_viewport_commands(
            ctx,
            &mut self.info,
            root.commands,
            &self.window,
            &mut actions,
        );
        if self.info.close_requested() {
            self.info.events.clear();
            self.closing = true;
            self.window.request_redraw();
        }
        let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
        // All drawing finishes while the window and its raw handle are live.
        unsafe {
            self.painter.paint(
                hwnd,
                [size.width.max(1), size.height.max(1)],
                output.pixels_per_point,
                &meshes,
                output.textures_delta,
                (self.warp, !actions.is_empty()),
            )?
        }
        #[cfg(feature = "image")]
        if let Some(image) = self.painter.screenshot.take() {
            let image = std::sync::Arc::new(image);
            for action in actions {
                if let egui_winit::ActionRequested::Screenshot(user_data) = action {
                    self.state
                        .egui_input_mut()
                        .events
                        .push(egui::Event::Screenshot {
                            viewport_id: ViewportId::ROOT,
                            user_data,
                            image: image.clone(),
                        });
                    self.window.request_redraw();
                }
            }
        }
        if std::mem::take(&mut self.app.compact_requested) && !self.closing {
            self.toggle()
        }
        Ok(false)
    }
}
impl Dashboard {
    fn event(&mut self, e: &WindowEvent, scale: f32) -> bool {
        let i = &mut self.input;
        match e {
            WindowEvent::CursorMoved { position, .. } => {
                i.pointer = Some([position.x as f32 / scale, position.y as f32 / scale])
            }
            WindowEvent::CursorLeft { .. } => i.pointer = None,
            WindowEvent::Focused(false) => {
                i.press_origin = None;
                i.click = None;
                self.pending.clear();
                i.shift = false
            }
            WindowEvent::ModifiersChanged(m) => i.shift = m.state().shift_key(),
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => match state {
                ElementState::Pressed => i.press_origin = i.pointer,
                ElementState::Released => {
                    if i.pointer.is_none() {
                        i.press_origin = None;
                    } else if i.press_origin.is_some() {
                        i.click = i.pointer;
                    }
                }
            },
            WindowEvent::MouseWheel { delta, .. } => {
                i.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y / 3.,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / (40. * scale),
                }
            }
            WindowEvent::KeyboardInput { event: k, .. } if k.state.is_pressed() => {
                let PhysicalKey::Code(code) = k.physical_key else {
                    return false;
                };
                if k.repeat
                    && matches!(
                        code,
                        KeyCode::Space
                            | KeyCode::Enter
                            | KeyCode::NumpadEnter
                            | KeyCode::KeyT
                            | KeyCode::F5
                    )
                {
                    return false;
                }
                if code == KeyCode::KeyT {
                    i.dark = !i.dark
                }
                i.key = key(code);
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false) => (),
            _ => return false,
        }
        if i.key.is_some() || i.click.is_some() || i.wheel != 0. {
            queue_input(&mut self.pending, *i);
            i.key = None;
            if i.click.take().is_some() {
                i.press_origin = None
            }
            i.wheel = 0.;
        }
        true
    }
}
const MAX_PENDING: usize = 128;

fn queue_input(queue: &mut std::collections::VecDeque<Input>, input: Input) {
    let scroll = |i: &Input| i.click.is_none() && i.key.is_none();
    if scroll(&input) {
        if !input.wheel.is_finite() || input.wheel == 0. {
            return;
        }
        // A direction change can hit a scroll boundary. Pointer position determines
        // the scroll target, so neither should be merged across events.
        if let Some(last) = queue.back_mut()
            && scroll(last)
            && last.pointer == input.pointer
            && last.shift == input.shift
            && last.press_origin == input.press_origin
            && last.dark == input.dark
            && last.wheel.signum() == input.wheel.signum()
            && (last.wheel + input.wheel).abs() <= 4096.
        {
            last.wheel += input.wheel;
            return;
        }
    }
    if queue.len() >= MAX_PENDING {
        if scroll(&input) {
            return;
        }
        // Preserve the order of discrete actions, including keyboard focus changes.
        let Some(index) = queue.iter().position(scroll) else {
            return;
        };
        queue.remove(index);
    }
    queue.push_back(input);
}

fn key(code: KeyCode) -> Option<u32> {
    use KeyCode::*;
    Some(match code {
        F1 => 112,
        F2 => 113,
        F3 => 114,
        F4 => 115,
        F5 => 116,
        F6 => 117,
        F7 => 118,
        F8 => 119,
        Tab => 9,
        Enter | NumpadEnter => 13,
        Space => 32,
        PageUp => 33,
        PageDown => 34,
        End => 35,
        Home => 36,
        ArrowLeft => 37,
        ArrowUp => 38,
        ArrowRight => 39,
        ArrowDown => 40,
        Digit1 | Numpad1 => 49,
        Digit2 | Numpad2 => 50,
        Digit3 | Numpad3 => 51,
        Digit4 | Numpad4 => 52,
        Digit5 | Numpad5 => 53,
        Digit6 | Numpad6 => 54,
        Digit7 | Numpad7 => 55,
        Digit8 | Numpad8 => 56,
        Digit9 | Numpad9 => 57,
        _ => return None,
    })
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    fn wheel(value: f32) -> Input {
        Input {
            wheel: value,
            ..Default::default()
        }
    }

    #[test]
    fn merges_fractional_scroll_only_for_the_same_target_and_direction() {
        let mut q = Default::default();
        for _ in 0..400 {
            queue_input(&mut q, wheel(0.25));
        }
        queue_input(&mut q, wheel(-1.));
        queue_input(
            &mut q,
            Input {
                pointer: Some([10., 20.]),
                ..wheel(-1.)
            },
        );
        queue_input(&mut q, wheel(f32::NAN));
        assert_eq!(
            q.iter().map(|i| i.wheel).collect::<Vec<_>>(),
            [100., -1., -1.]
        );
    }

    #[test]
    fn saturated_scroll_preserves_single_click_and_keyboard_order() {
        let mut q = Default::default();
        let tab = Input {
            key: key(KeyCode::Tab),
            ..Default::default()
        };
        queue_input(&mut q, tab);
        for _ in 0..MAX_PENDING {
            queue_input(&mut q, wheel(1.));
            queue_input(&mut q, wheel(-1.));
        }
        let point = Some([15., 30.]);
        queue_input(
            &mut q,
            Input {
                click: point,
                press_origin: point,
                ..Default::default()
            },
        );
        queue_input(&mut q, tab);
        assert_eq!(q.len(), MAX_PENDING);
        assert_eq!(q[0].key, Some(9));
        assert_eq!(q.iter().filter(|i| i.click.is_some()).count(), 1);
        assert_eq!(q[MAX_PENDING - 2].click, point);
        assert_eq!(q[MAX_PENDING - 1].key, Some(9));
    }
}
