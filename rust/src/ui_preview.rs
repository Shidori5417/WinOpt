//! Read-only engine preview, hosted in a separate process.
use windows_sys::Win32::{Storage::FileSystem::GetDiskFreeSpaceExW, System::SystemInformation::*};
use winopt_ui::{Canvas, Color, Input, Rect};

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
fn hit(point: Option<[f32; 2]>, [l, t, r, b]: Rect) -> bool {
    point.is_some_and(|[x, y]| (l..r).contains(&x) && (t..b).contains(&y))
}
fn draw(c: &mut Canvas, i: Input, s: &mut Snapshot) {
    let w = c.width;
    let h = c.height;
    let margin = (w * 0.06).max((w - 1100.) / 2.);
    let right = w - margin;
    let top = (h - 480.).max(0.) * 0.40;
    let (bg, panel, ink, muted, border, blue, green) = if i.dark {
        (
            0x090a0d, 0x14161b, 0xf6f7fa, 0xadb4c3, 0x30343c, 0x78aaff, 0x59dbb7,
        )
    } else {
        (
            0xf4f6fa, 0xffffff, 0x10151f, 0x49566c, 0xdfe4ed, 0x2059bc, 0x087b60,
        )
    };
    c.clear = rgb(bg);
    let refresh = [right - 135., top + 81., right, top + 121.];
    if hit(i.click, refresh) || i.key == Some(0x74) {
        *s = Snapshot::read()
    }
    for j in 0..3 {
        let x = margin + 10. * j as f32;
        c.rounded(
            [x, top + 34. - 6. * j as f32, x + 7., top + 45.],
            2.,
            rgb(blue),
        );
    }
    c.label(
        [margin + 42., top + 12., right - 180., top + 55.],
        "WinOpt UI",
        18.,
        true,
        rgb(ink),
    );
    c.label(
        [right - 165., top + 12., right, top + 55.],
        if c.warp {
            "Direct3D 11  /  WARP"
        } else {
            "Direct3D 11  /  GPU"
        },
        14.,
        false,
        rgb(muted),
    );
    c.label(
        [margin, top + 70., right - 150., top + 128.],
        "Sistem özeti",
        36.,
        true,
        rgb(ink),
    );
    c.label(
        [margin, top + 127., right, top + 158.],
        format!("Son ölçüm   {}", s.time),
        15.,
        false,
        rgb(muted),
    );
    c.rounded(
        refresh,
        8.,
        rgb(if hit(i.pointer, refresh) {
            0x1745b2
        } else {
            0x235dd2
        }),
    );
    c.label(
        [refresh[0] + 23., refresh[1], right, refresh[3]],
        "Yenile    F5",
        15.,
        true,
        rgb(0xffffff),
    );
    let width = (right - margin - 18.) / 2.;
    for (index, (name, data, tint)) in [("Bellek", s.ram, blue), ("Sistem diski", s.disk, green)]
        .into_iter()
        .enumerate()
    {
        let x = margin + index as f32 * (width + 18.);
        let y = top + 182.;
        let end = x + width;
        let card = [x, y, end, y + 220.];
        c.rounded(
            card,
            15.,
            rgb(if hit(i.pointer, card) { tint } else { border }),
        );
        c.rounded([x + 1., y + 1., end - 1., y + 219.], 14., rgb(panel));
        c.label(
            [x + 24., y + 17., end - 18., y + 57.],
            name,
            19.,
            true,
            rgb(ink),
        );
        let Some((used, total)) = data else {
            c.label(
                [x + 24., y + 60., end, y + 120.],
                "Veri yok",
                25.,
                true,
                rgb(muted),
            );
            continue;
        };
        let ratio = used as f32 / total as f32;
        c.label(
            [x + 24., y + 58., end, y + 125.],
            format!("%{:.0}", 100. * ratio),
            46.,
            true,
            rgb(tint),
        );
        let step = (width - 48.) / 40.;
        for j in 0..40 {
            let a = x + 24. + step * j as f32;
            c.rect(
                [a, y + 133., a + step - 2., y + 153.],
                rgb(if (j as f32) < (ratio * 40.).round() {
                    tint
                } else {
                    border
                }),
            );
        }
        let gib = |v: u64| v as f64 / 1073741824.;
        c.label(
            [x + 24., y + 162., end - 12., y + 206.],
            format!("{:.1} / {:.1} GiB kullanılıyor", gib(used), gib(total)).replace('.', ","),
            15.,
            false,
            rgb(muted),
        );
    }
    c.line([margin, top + 430.], [right, top + 430.], 1., rgb(border));
    c.label(
        [margin, top + 438., right - 180., top + 480.],
        "T   Tema değiştir     /     F5   Yenile",
        14.,
        false,
        rgb(muted),
    );
    c.label(
        [right - 163., top + 438., right, top + 480.],
        "Önizleme   /   v1.2.0",
        14.,
        false,
        rgb(muted),
    );
}
pub fn run(warp: bool) -> windows::core::Result<()> {
    let mut s = Snapshot::read();
    winopt_ui::run("WinOpt UI • Önizleme", warp, move |c, i| {
        draw(c, i, &mut s)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_is_not_zero() {
        assert_eq!(usage(0, 0), None);
        assert_eq!(usage(5, 6), None);
        assert_eq!(usage(5, 5), Some((0, 5)));
    }
    #[test]
    fn refresh_has_exclusive_edges() {
        assert!(hit(Some([2., 1.]), [2., 1., 3., 4.]));
        assert!(!hit(Some([3., 4.]), [2., 1., 3., 4.]));
    }
}
