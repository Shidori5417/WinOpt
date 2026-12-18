//! Native WinOpt workspace. Mutating operations stay in the full desktop review flow.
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
const NAV: [(&str, u32, &str); 7] = [
    ("Genel bakış", 112, "F1"),
    ("Canlı izleme", 113, "F2"),
    ("Ayar denetimi", 114, "F3"),
    ("Profiller", 115, "F4"),
    ("Tüm araçlar", 117, "F6"),
    ("Sistem sağlığı", 118, "F7"),
    ("Donanım", 119, "F8"),
];

#[derive(Default)]
struct Shell {
    page: usize,
    nav: [Control; NAV.len()],
    health: crate::native_health::Health,
    hardware: crate::native_hardware::Hardware,
    monitor: crate::native_monitor::Monitor,
    catalog: crate::native_catalog::Catalog,
    profiles: crate::native_profiles::Profiles,
    tools: [Control; 12],
    prev: Control,
    next: Control,
    group: usize,
    capacity: usize,
    tool_wheel: f32,
    sort: Control,
    alphabetical: bool,
    failed: bool,
}
fn launch(page: usize, key: Option<&str>) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.arg("--desktop-page").arg(page.to_string());
    if let Some(value) = key {
        cmd.arg(value);
    }
    cmd.spawn().map(|_| ())
}
fn tool_index(position: usize, alphabetical: bool) -> usize {
    static SORTED: std::sync::LazyLock<Vec<usize>> = std::sync::LazyLock::new(|| {
        let mut ids: Vec<_> = (0..crate::pages::PAGES.len()).collect();
        ids.sort_by_cached_key(|&index| {
            crate::pages::PAGES[index]
                .name
                .chars()
                .map(|c| {
                    let lower = match c {
                        'I' => 'ı',
                        'İ' => 'i',
                        _ => c.to_ascii_lowercase(),
                    };
                    let lower = lower.to_lowercase().next().unwrap_or(lower);
                    " abcçdefgğhıijklmnoöprstuüvyz"
                        .find(lower)
                        .unwrap_or(100 + lower as usize)
                })
                .collect::<Vec<_>>()
        });
        ids
    });
    if alphabetical {
        SORTED[position]
    } else {
        position
    }
}

impl Shell {
    fn draw(&mut self, ui: &mut Ui<'_>, left: f32, right: f32) {
        let s = ui.style;
        let h = ui.canvas.height;
        let cols = if right - left >= 690. { 3 } else { 2 };
        let rows = if h < 570. { 4 } else { 5 };
        let per = (rows * cols).min(12);
        let count = crate::pages::PAGES.len();
        let groups = count.div_ceil(per);
        if self.capacity != per {
            let anchor = ui
                .focus
                .current()
                .and_then(|id| id.checked_sub(200))
                .filter(|index| *index < count)
                .unwrap_or(self.group * self.capacity);
            self.group = anchor / per;
            self.capacity = per;
        }
        self.group = self.group.min(groups - 1);
        let mut ids = match self.page {
            0 => vec![1, 2, 3],
            1 => vec![10, 11, 12],
            2 => self.catalog.ids(),
            3 => self.profiles.ids(),
            5 => self.health.ids(),
            6 => self.hardware.ids(),
            _ => (200 + self.group * per..200 + count.min((self.group + 1) * per))
                .chain([40, 41, 42])
                .collect(),
        };
        ids.extend(100..100 + NAV.len());
        ui.focus.navigate(ui.input, &ids);
        ui.canvas.rect([0., 0., 184., h], s.surface);
        ui.canvas.line([184., 0.], [184., h], 1., s.edge);
        for j in 0..3 {
            let x = 25. + 9. * j as f32;
            ui.canvas
                .rounded_rect([x, 40. - 6. * j as f32, x + 6., 51.], 2., s.accent);
        }
        ui.canvas
            .label([62., 16., 178., 62.], "WinOpt", 22., true, s.text);
        ui.canvas.line([22., 70.], [162., 70.], 1., s.edge);
        let mut target = self.page;
        for (j, &(title, key, hint)) in NAV.iter().enumerate() {
            let t = 86. + j as f32 * 43.;
            if ui.menu_item(
                &mut self.nav[j],
                100 + j,
                [13., t, 171., t + 36.],
                title,
                j == self.page,
            ) || ui.input.key == Some(key)
            {
                target = j;
            }
            ui.canvas
                .label([143., t, 169., t + 36.], hint, 12., false, s.muted);
        }
        if self.page != target {
            if self.page == 1 {
                self.monitor.leave();
            }
            if self.page == 2 {
                self.catalog = Default::default();
            }
            if self.page == 3 {
                self.profiles = Default::default();
            }
            if self.page == 5 {
                self.health = Default::default();
            }
            if self.page == 6 {
                self.hardware = Default::default();
            }
            *ui.focus = Focus::default();
            self.tool_wheel = 0.;
            self.page = target;
            self.failed = false;
            ui.input.key = None;
            ui.input.click = None;
            ui.canvas.request_repaint_after(1);
        }
        ui.canvas.line([22., h - 98.], [162., h - 98.], 1., s.edge);
        ui.canvas.label(
            [26., h - 88., 174., h - 57.],
            "T    Temayı değiştir",
            14.,
            false,
            s.muted,
        );
        ui.canvas.label(
            [26., h - 54., 174., h - 22.],
            concat!("WinOpt UI   ", env!("CARGO_PKG_VERSION")),
            13.,
            true,
            s.text,
        );
        let area = [left, 30., right, h - 55.];
        let result = match self.page {
            0 => return,
            1 => {
                self.monitor.draw(ui, area);
                None
            }
            2 => self.catalog.draw(ui, area).map(|page| launch(page, None)),
            5 => {
                self.health.draw(ui, area);
                None
            }
            6 => {
                self.hardware.draw(ui, area);
                None
            }
            3 => self
                .profiles
                .draw(ui, area)
                .map(|key| launch(22, Some(&key))),
            _ => {
                ui.canvas
                    .label([left, 25., right, 71.], "Tüm araçlar", 30., true, s.text);
                ui.canvas.label(
                    [left, 73., right, 104.],
                    "Seçtiğiniz araç klasik arayüzde ayrı bir pencerede açılır.",
                    15.,
                    false,
                    s.muted,
                );
                if ui.button(
                    &mut self.sort,
                    42,
                    [right - 142., 28., right, 68.],
                    if self.alphabetical {
                        "Varsayılan sıra"
                    } else {
                        "A–Z sırala"
                    },
                ) {
                    self.alphabetical = !self.alphabetical;
                    self.group = 0;
                    self.tool_wheel = 0.;
                    self.tools = Default::default();
                    ui.canvas.request_repaint_after(1);
                }
                let back = ui.button(
                    &mut self.prev,
                    40,
                    [left, h - 100., left + 110., h - 58.],
                    "Önceki",
                );
                let next = ui.button(
                    &mut self.next,
                    41,
                    [right - 110., h - 100., right, h - 58.],
                    "Sonraki",
                );
                let old_group = self.group;
                if back || matches!(ui.input.key, Some(37 | 33)) {
                    self.group = (self.group + groups - 1) % groups;
                } else if next || matches!(ui.input.key, Some(39 | 34)) {
                    self.group = (self.group + 1) % groups;
                } else if ui.input.key == Some(36) {
                    self.group = 0;
                } else if ui.input.key == Some(35) {
                    self.group = groups - 1;
                } else if let Some(key @ (49..=57 | 97..=105)) = ui.input.key {
                    let page = (key % 16 - 1) as usize;
                    if page < groups {
                        self.group = page;
                    }
                } else if ui.input.wheel != 0. && contains(ui.input.pointer, [left, 0., right, h]) {
                    self.tool_wheel += ui.input.wheel;
                    let steps = self.tool_wheel.trunc() as isize;
                    self.tool_wheel -= steps as f32;
                    self.group = self.group.saturating_add_signed(-steps).min(groups - 1);
                }
                if ui.input.wheel == 0. && self.group != old_group {
                    self.tool_wheel = 0.;
                }
                if self.group != old_group && ui.focus.current().is_some_and(|id| id >= 200) {
                    *ui.focus = Focus::default();
                }
                ui.canvas.label(
                    [(left + right) * 0.5 - 20., h - 100., right - 122., h - 58.],
                    format!("{} / {}", self.group + 1, groups),
                    15.,
                    true,
                    s.muted,
                );
                let mut request = None;
                let dx = (right - left + 12.) / cols as f32;
                let dy = ((h - 233.) / rows as f32).min(75.);
                for j in self.group * per..count.min((self.group + 1) * per) {
                    let index = tool_index(j, self.alphabetical);
                    let item = &crate::pages::PAGES[index];
                    let k = j % per;
                    let x = left + (k % cols) as f32 * dx;
                    let y = 120. + (k / cols) as f32 * dy;
                    if ui.menu_item(
                        &mut self.tools[k],
                        200 + j,
                        [x, y, x + dx - 12., y + dy - 11.],
                        item.name,
                        false,
                    ) {
                        request = Some(launch(index, None));
                    }
                }
                request
            }
        };
        if let Some(outcome) = result {
            self.failed = outcome.is_err();
        }
        let hint = if self.failed {
            "Pencere açılamadı. Tekrar deneyin."
        } else {
            match self.page {
                1 => "Grafiklerde önceki ölçümleri görmek için imleci çizgiye taşıyın.",
                2 => "←  →    Kategori değiştir       /       F5   Yenile",
                3 => "Profil, klasik arayüzde ayrı bir pencerede açılır.",
                5 => "←  →    Sayfa değiştir       /       F5   Yenile",
                6 => "←  →    Bileşen değiştir       /       ↑  ↓    Ayrıntılarda gezin",
                _ => "1–9   Sayfa seç     /     ←  → veya tekerlek   Sayfa değiştir",
            }
        };
        ui.canvas
            .label([left, h - 45., right, h - 10.], hint, 14., false, s.muted);
    }
}

#[derive(Default)]
struct View {
    shell: Shell,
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
        let left = 184. + ((w - 184.) * 0.045).max((w - 1264.) * 0.5);
        let right = w - left + 184.;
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
        self.shell.draw(
            &mut Ui {
                canvas: c,
                input: i,
                focus: &mut self.focus,
                style,
                now,
            },
            left,
            right,
        );
        if self.shell.page != 0 {
            return;
        }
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
        ui.canvas.label(
            [left, y + 12., right - 230., y + 55.],
            "Kaynak kullanımı",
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
            "F1–F4, F6–F8   Menü",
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
    let (light, slow) = crate::desktop::native_appearance();
    view.shell.monitor = crate::native_monitor::Monitor::with_power_saver(slow);
    winopt_ui::run_with_theme("WinOpt UI", warp, !light, move |c, i| {
        view.draw(c, i, &mut s, start.elapsed().as_secs_f64())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alphabetical_tools_preserve_all_original_routes() {
        let count = crate::pages::PAGES.len();
        let mut sorted: Vec<_> = (0..count).map(|i| tool_index(i, true)).collect();
        assert_eq!(crate::pages::PAGES[sorted[0]].name, "Ağ ayarları");
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            (0..count).map(|i| tool_index(i, false)).collect::<Vec<_>>()
        );
    }
    #[test]
    fn menu_hints_are_unique_and_leave_f5_for_refresh() {
        for (index, &(_, key, hint)) in NAV.iter().enumerate() {
            assert_eq!(hint, format!("F{}", key - 111));
            assert_ne!(key, 116);
            assert!(NAV[..index].iter().all(|entry| entry.1 != key));
            assert!(86. + index as f32 * 43. + 36. < 500. - 98.);
        }
    }
    #[test]
    fn tool_pages_accept_digits_and_accumulate_wheel_without_wrapping() {
        let mut view = View::default();
        let mut snapshot = Snapshot {
            ram: None,
            disk: None,
            time: String::new(),
        };
        for (key, wheel, x, expected) in [
            (117, 0., 300., 0),
            (51, 0., 300., 2),
            (57, 0., 300., 2),
            (0, -1., 300., 2),
            (97, 0., 300., 0),
            (0, 1., 300., 0),
            (0, -1., 50., 0),
            (0, -0.5, 300., 0),
            (0, -0.5, 300., 1),
            (0, 1., 300., 0),
        ] {
            let mut c = Canvas::new(1100., 550., false);
            view.draw(
                &mut c,
                Input {
                    key: Some(key),
                    wheel,
                    pointer: Some([x, 180.]),
                    ..Default::default()
                },
                &mut snapshot,
                0.,
            );
            assert_eq!(view.shell.group, expected);
        }
    }
    #[test]
    fn resizing_keeps_the_focused_tool_visible() {
        let mut view = View::default();
        let mut snapshot = Snapshot {
            ram: None,
            disk: None,
            time: String::new(),
        };
        for (width, key, expected) in [
            (1100., 117, None),
            (1100., 34, None),
            (1100., 9, Some(212)),
            (760., 0, Some(212)),
            (760., 36, None),
            (760., 9, Some(200)),
        ] {
            let mut c = Canvas::new(width, 550., false);
            view.draw(
                &mut c,
                Input {
                    key: Some(key),
                    ..Default::default()
                },
                &mut snapshot,
                0.,
            );
            assert_eq!(view.shell.page, 4);
            assert_eq!(view.focus.current(), expected);
        }
    }
    #[test]
    fn navigation_consumes_activation_and_resets_page_focus() {
        let mut view = View::default();
        let mut snapshot = Snapshot {
            ram: None,
            disk: None,
            time: String::new(),
        };
        let mut c = Canvas::new(760., 500., false);
        let click = Some([70., 233.]);
        view.draw(
            &mut c,
            Input {
                press_origin: click,
                click,
                ..Default::default()
            },
            &mut snapshot,
            0.,
        );
        assert_eq!(view.shell.page, 3);
        assert_eq!(view.focus.current(), None);
        c.reset();
        view.draw(
            &mut c,
            Input {
                key: Some(9),
                ..Default::default()
            },
            &mut snapshot,
            1.,
        );
        assert_eq!(view.focus.current(), Some(10));
        c.reset();
        view.draw(
            &mut c,
            Input {
                key: Some(112),
                ..Default::default()
            },
            &mut snapshot,
            2.,
        );
        assert_eq!(view.shell.page, 0);
        assert_eq!(view.focus.current(), None);
    }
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
