//! Live history is owned by the desktop window and discarded on navigation.
use std::collections::VecDeque;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};
#[derive(Default)]
pub struct Chart {
    pub area: RECT,
    history: VecDeque<[Option<f64>; 3]>,
}
fn percentage(n: f64) -> Option<f64> {
    (0.0..=100.).contains(&n).then_some(n)
}
fn sample(text: &str) -> Option<[Option<f64>; 3]> {
    let cpu = text
        .split_once("CPU %")?
        .1
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let mut ram = text.split_once("RAM ")?.1.split_whitespace();
    let used: f64 = ram.next()?.parse().ok()?;
    let total: f64 = ram.nth(1)?.parse().ok()?;
    let gpu = text
        .split_once("GPU yükü")?
        .1
        .split_whitespace()
        .next()?
        .parse()
        .ok()
        .and_then(percentage);
    Some([percentage(cpu), percentage(100. * used / total), gpu])
}
impl Chart {
    pub fn append(&mut self, text: &str) {
        if let Some(row) = sample(text) {
            if self.history.len() == 60 {
                self.history.pop_front();
            }
            self.history.push_back(row);
        }
    }
    pub fn paint(&self, hwnd: HWND, font: HFONT) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let area = self.area;
            let h = (area.bottom - area.top) / 3;
            if h >= 42 && !dc.is_null() {
                let saved = SaveDC(dc);
                SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                for (i, (name, color)) in [
                    ("İşlemci", 0xbe7013),
                    ("Bellek", 0xb84975),
                    ("Ekran kartı", 0x746e00),
                ]
                .into_iter()
                .enumerate()
                {
                    let top = area.top + h * i as i32;
                    let rect = RECT {
                        top,
                        bottom: top + h - 6,
                        ..area
                    };
                    let brush = CreateSolidBrush(0xfaf6f3);
                    FillRect(dc, &rect, brush);
                    DeleteObject(brush);
                    SetTextColor(dc, color);
                    let label = self
                        .history
                        .back()
                        .and_then(|v| v[i])
                        .map_or_else(|| format!("{name}   —"), |n| format!("{name}   %{n:.1}"));
                    let wide: Vec<_> = label.encode_utf16().collect();
                    TextOutW(dc, area.left + 8, top + 2, wide.as_ptr(), wide.len() as i32);
                    let pen = CreatePen(PS_SOLID, 2, color);
                    let old = SelectObject(dc, pen);
                    let mut connected = false;
                    for (j, row) in self.history.iter().rev().enumerate() {
                        if let Some(n) = row[i] {
                            let x = area.right - 10 - j as i32 * (area.right - area.left - 20) / 59;
                            let y = rect.bottom - 5 - (n * (h - 38) as f64 / 100.).round() as i32;
                            if connected {
                                LineTo(dc, x, y);
                            } else {
                                MoveToEx(dc, x + 2, y, std::ptr::null_mut());
                                LineTo(dc, x, y);
                            }
                            connected = true;
                        } else {
                            connected = false;
                        }
                    }
                    SelectObject(dc, old);
                    DeleteObject(pen);
                }
                RestoreDC(dc, saved);
            }
            EndPaint(hwnd, &ps);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gaps_do_not_look_like_zero() {
        let mut chart = Chart::default();
        for _ in 0..65 {
            chart.append("10:21:05   CPU %12.0   RAM 8.00 / 16.00 GiB\nGPU yükü  Veri yok\n");
        }
        assert_eq!(chart.history.len(), 60);
        assert_eq!(chart.history[0], [Some(12.), Some(50.), None]);
        assert_eq!(
            sample("CPU %85.0 RAM 1 / 4 GiB\nGPU yükü  19.2 %").unwrap()[2],
            Some(19.2)
        );
    }
}
