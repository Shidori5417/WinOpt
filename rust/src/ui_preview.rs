//! Read-only engine preview, hosted in a separate process.
use windows_sys::Win32::{Storage::FileSystem::GetDiskFreeSpaceExW, System::SystemInformation::*};
use winopt_ui::{
    Canvas, Color, Input,
    controls::{Control, Focus, Style, Ui, contains},
    motion::{Scroll, Tween, mix},
};

type Usage = Option<(u64, u64)>;
struct Snapshot {
    ram: Usage,
    disk: Usage,
    time: String,
}
fn usage(total: u64, free: u64) -> Usage {
    (total > 0 && free <= total).then(|| (total - free, total))
}
impl Snapshot {
    fn read() -> Self {
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mut root = [0u16; 260];
        let (mut total, mut free) = (0, 0);
        // Only query the drive containing Windows. Never follow a user supplied path.
        let (ram, disk) = unsafe {
            let ram = if GlobalMemoryStatusEx(&mut m) != 0 {
                usage(m.ullTotalPhys, m.ullAvailPhys)
            } else {
                None
            };
            let n = GetWindowsDirectoryW(root.as_mut_ptr(), root.len() as u32);
            root[3] = 0;
            let disk = if n >= 3
                && root[1] == 58
                && GetDiskFreeSpaceExW(root.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
                    != 0
            {
                usage(total, free)
            } else {
                None
            };
            (ram, disk)
        };
        Self {
            ram,
            disk,
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
        }
    }
}
fn rgb(n: u32) -> Color {
    let c = |s: u32| ((n >> s) & 255) as f32 / 255.;
    [c(16), c(8), c(0), 1.]
}
#[derive(Default)]
struct View {
    focus: Focus,
    refresh: Control,
    unit: Control,
    details: Control,
    bars: [Tween; 2],
    glow: [Tween; 2],
    scroll: Scroll,
    show_free: bool,
    expanded: bool,
}

impl View {
    fn draw(&mut self, c: &mut Canvas, i: Input, s: &mut Snapshot, now: f64) {
        let w = c.width;
        let h = c.height;
        let left = (w * 0.06).max((w - 1080.) * 0.5);
        let right = w - left;
        let half = (right - left - 16.) / 2.;
        let (bg, surface, text, muted, edge, accent, green) = if i.dark {
            (
                0x090a0d, 0x15171c, 0xf6f7fa, 0xadb4c3, 0x30343c, 0x81b2ff, 0x59dbb7,
            )
        } else {
            (
                0xf3f5fa, 0xffffff, 0x10151f, 0x49566c, 0xdce1ea, 0x2059bc, 0x087b60,
            )
        };
        let style = Style {
            surface: rgb(surface),
            text: rgb(text),
            muted: rgb(muted),
            edge: rgb(edge),
            accent: rgb(accent),
        };
        c.clear = rgb(bg);
        self.focus.navigate(i, &[1, 2, 3]);
        let compact = h < 550.;
        let content = if !self.expanded {
            496.
        } else if compact {
            580.
        } else {
            620.
        };
        let max = (content - h).max(0.);
        let wheel = match i.key {
            Some(0x24 | 9) => 100.,
            Some(0x23) => -100.,
            Some(0x22 | 0x28) => -2.,
            Some(0x21 | 0x26) => 2.,
            _ => i.wheel,
        };
        let offset = self.scroll.update(wheel, max, now, i.reduced_motion);
        if self.scroll.active() {
            c.request_animation_frame();
        }
        if max > 0. {
            let a = offset / content * h;
            c.rounded_rect([w - 7., a, w - 3., a + h * h / content], 2., style.muted);
        }
        let y = (h - 620.).max(0.) * 0.4 - offset;
        let mut ui = Ui {
            canvas: c,
            input: i,
            focus: &mut self.focus,
            style,
            now,
        };
        for j in 0..3 {
            let x = left + 9. * j as f32;
            ui.canvas.rounded_rect(
                [x, y + 34. - 6. * j as f32, x + 6., y + 45.],
                2.,
                style.accent,
            );
        }
        ui.canvas.label(
            [left + 38., y + 12., right - 230., y + 55.],
            "WinOpt UI",
            18.,
            true,
            style.text,
        );
        ui.canvas.label(
            [right - 190., y + 12., right, y + 55.],
            if ui.canvas.warp {
                "Direct3D 11   /   WARP"
            } else {
                "Direct3D 11   /   GPU"
            },
            15.,
            false,
            style.muted,
        );
        ui.canvas
            .line([left, y + 68.], [right, y + 68.], 1., style.edge);
        ui.canvas.label(
            [left, y + 80., right - 150., y + 134.],
            "Sistem özeti",
            34.,
            true,
            style.text,
        );
        if ui.button(
            &mut self.refresh,
            1,
            [right - 130., y + 97., right, y + 139.],
            "Yenile    F5",
        ) || i.key == Some(0x74)
        {
            *s = Snapshot::read();
        }
        ui.canvas.label(
            [left, y + 131., right - 150., y + 156.],
            format!("Son ölçüm   {}", s.time),
            15.,
            false,
            style.muted,
        );
        let was_open = self.expanded;
        ui.toggle(
            &mut self.unit,
            2,
            [left, y + 387., left + half, y + 435.],
            "Boş kapasiteyi göster",
            &mut self.show_free,
        );
        ui.disclosure(
            &mut self.details,
            3,
            [right - half, y + 387., right, y + 435.],
            "Ölçüm ayrıntıları",
            &mut self.expanded,
        );
        if was_open != self.expanded {
            ui.canvas.reset();
            self.draw(
                c,
                Input {
                    click: None,
                    press_origin: None,
                    key: None,
                    wheel: 0.,
                    ..i
                },
                s,
                now,
            );
            return;
        }
        for (idx, (name, data, tint)) in [
            ("Bellek", s.ram, style.accent),
            ("Sistem diski", s.disk, rgb(green)),
        ]
        .into_iter()
        .enumerate()
        {
            let l = left + idx as f32 * (half + 16.);
            let r = l + half;
            let t = y + 177.;
            let rect = [l, t, r, t + 192.];
            let hover = ui.animate(
                &mut self.glow[idx],
                u8::from(contains(i.pointer, rect)) as f32,
                0.16,
            );
            ui.canvas
                .rounded_rect(rect, 15., mix(style.edge, tint, hover));
            ui.canvas
                .rounded_rect([l + 1., t + 1., r - 1., t + 191.], 14., style.surface);
            ui.canvas.circle([l + 26., t + 32.], 5., tint);
            ui.canvas.label(
                [l + 41., t + 12., r - 12., t + 52.],
                name,
                18.,
                true,
                style.text,
            );
            let Some((used, total)) = data else {
                ui.canvas.label(
                    [l + 20., t + 50., r - 12., t + 113.],
                    "Veri yok",
                    24.,
                    true,
                    style.muted,
                );
                continue;
            };
            let amount = if self.show_free { total - used } else { used };
            let ratio = amount as f32 / total as f32;
            ui.canvas.label(
                [l + 20., t + 48., r - 12., t + 111.],
                format!("%{:.0}", 100. * ratio),
                42.,
                true,
                tint,
            );
            ui.progress(
                &mut self.bars[idx],
                [l + 22., t + 119., r - 22., t + 129.],
                ratio,
                tint,
            );
            let label = if self.show_free {
                "boş"
            } else {
                "kullanılıyor"
            };
            ui.canvas.label(
                [l + 22., t + 136., r - 9., t + 181.],
                format!("{} / {} GiB {label}", gib(amount), gib(total)),
                15.,
                false,
                style.muted,
            );
        }
        let footer = if self.expanded {
            ui.canvas.rounded_rect(
                [left, y + 451., right, y + if compact { 531. } else { 559. }],
                10.,
                style.surface,
            );
            for (idx, (title, data)) in [("Bellek", s.ram), ("Sistem diski", s.disk)]
                .into_iter()
                .enumerate()
            {
                let top = y + if compact {
                    455. + idx as f32 * 32.
                } else {
                    461. + idx as f32 * 44.
                };
                ui.canvas.label(
                    [left + 18., top, left + 170., top + 40.],
                    title,
                    15.,
                    true,
                    style.text,
                );
                let text = data.map_or_else(
                    || "Veri yok".into(),
                    |(used, total)| {
                        format!(
                            "{} GiB kullanımda      /      {} GiB boş",
                            gib(used),
                            gib(total - used)
                        )
                    },
                );
                ui.canvas.label(
                    [left + 178., top, right - 10., top + 40.],
                    text,
                    15.,
                    false,
                    style.muted,
                );
            }
            if compact { 534. } else { 567. }
        } else {
            443.
        };
        ui.canvas.label(
            [left, y + footer, right - 172., y + footer + 42.],
            "T   Tema      /      F5   Yenile      /      Tab   Odak",
            14.,
            false,
            style.muted,
        );
        ui.canvas.label(
            [right - 155., y + footer, right, y + footer + 42.],
            concat!("Önizleme   /   v", env!("CARGO_PKG_VERSION")),
            14.,
            false,
            style.muted,
        );
    }
}
fn gib(v: u64) -> String {
    format!("{:.1}", v as f64 / 1073741824.).replace('.', ",")
}

pub fn run(warp: bool) -> windows::core::Result<()> {
    let mut s = Snapshot::read();
    let mut view = View::default();
    let start = std::time::Instant::now();
    winopt_ui::run("WinOpt UI • Önizleme", warp, move |c, i| {
        view.draw(c, i, &mut s, start.elapsed().as_secs_f64())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_controls_and_idle_frames_follow_motion_preference() {
        for reduced_motion in [false, true] {
            let mut view = View::default();
            let mut snapshot = Snapshot {
                ram: Some((3, 4)),
                disk: None,
                time: "12:30".into(),
            };
            let mut c = Canvas::new(760., 500., false);
            for (step, key) in [9, 9, 32, 9, 13, 35].into_iter().enumerate() {
                c.reset();
                view.draw(
                    &mut c,
                    Input {
                        key: Some(key),
                        reduced_motion,
                        ..Default::default()
                    },
                    &mut snapshot,
                    step as f64,
                );
                if reduced_motion {
                    assert!(!c.animation_requested());
                }
            }
            assert!(view.show_free && view.expanded);
            assert_eq!(c.animation_requested(), !reduced_motion);
            c.reset();
            view.draw(&mut c, Input::default(), &mut snapshot, 8.);
            assert!(!c.animation_requested());
            assert_eq!(view.scroll.update(0., 80., 8., false), 80.);
        }
    }
    #[test]
    fn missing_is_not_zero() {
        assert_eq!(usage(0, 0), None);
        assert_eq!(usage(5, 6), None);
        assert_eq!(usage(5, 5), Some((0, 5)));
    }
    #[test]
    fn refresh_has_exclusive_edges() {
        assert!(contains(Some([2., 1.]), [2., 1., 3., 4.]));
        assert!(!contains(Some([3., 4.]), [2., 1., 3., 4.]));
    }
}
