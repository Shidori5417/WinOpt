use crate::{panels::fold, theme::*};
use eframe::egui::*;
use std::path::Path;

#[derive(serde::Deserialize)]
struct Entry {
    name: String,
    path: String,
    bytes: u64,
    directory: bool,
}
pub struct Map {
    root: String,
    entries: Vec<Entry>,
}

// Divide along the longest axis, balancing the two byte totals.
fn layout(rect: Rect, weights: &[f64], out: &mut Vec<Rect>) {
    if weights.len() <= 1 {
        if !weights.is_empty() {
            out.push(rect)
        }
        return;
    }
    let total = weights.iter().sum::<f64>();
    let mut n = 1;
    let mut part = weights[0];
    while n + 1 < weights.len() && part + weights[n] * 0.5 < total * 0.5 {
        part += weights[n];
        n += 1
    }
    let ratio = (part / total) as f32;
    let (mut a, mut b) = (rect, rect);
    if rect.width() > rect.height() {
        a.max.x = rect.left() + ratio * rect.width();
        b.min.x = a.max.x
    } else {
        a.max.y = rect.top() + ratio * rect.height();
        b.min.y = a.max.y
    }
    layout(a, &weights[..n], out);
    layout(b, &weights[n..], out);
}
impl Map {
    pub fn parse(root: &str, raw: &str) -> Option<Self> {
        Some(Self {
            root: root.into(),
            entries: serde_json::from_str(raw).ok()?,
        })
    }
    pub fn show(&self, ui: &mut Ui, p: Palette, filter: &str) -> Option<String> {
        let q = fold(filter);
        let rows: Vec<_> = self
            .entries
            .iter()
            .filter(|e| q.is_empty() || fold(&e.name).contains(&q))
            .collect();
        let total = rows.iter().map(|e| e.bytes as f64).sum::<f64>();
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(parent) = Path::new(&self.root).parent()
                && ui.button("Üst klasör").clicked()
            {
                next = Some(parent.display().to_string());
            }
            ui.strong(&self.root);
            ui.colored_label(
                p.muted,
                format!("{} öğe   •   {:.2} GiB", rows.len(), total / 1073741824.),
            );
        });
        if total > 0. {
            let mut weights = rows
                .iter()
                .take(18)
                .take_while(|e| e.bytes > 0)
                .map(|e| e.bytes as f64)
                .collect::<Vec<_>>();
            let visible = weights.len();
            let rest = rows[visible..].iter().map(|e| e.bytes as f64).sum::<f64>();
            if rest > 0. {
                weights.push(rest)
            }
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 190.), Sense::hover());
            let mut tiles = Vec::new();
            layout(rect, &weights, &mut tiles);
            for (k, tile) in tiles.into_iter().enumerate() {
                if tile.width() < 4. || tile.height() < 4. {
                    continue;
                }
                let tile = tile.shrink(1.5);
                let e = rows.get(k).filter(|_| k < visible);
                let folder = e.is_some_and(|x| x.directory);
                let title = e.map_or("Diğer", |x| &x.name);
                let info = format!(
                    "{:.1}%   •   {:.1} MiB",
                    100. * weights[k] / total,
                    weights[k] / 1048576.
                );
                let resp = ui
                    .interact(
                        tile,
                        ui.id().with(("tile", k)),
                        if folder {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    )
                    .on_hover_text(format!("{title}\n{info}"));
                let color = [p.accent, p.green, p.purple, p.warn][k % 4];
                ui.painter().rect_filled(
                    tile,
                    4.,
                    p.panel
                        .lerp_to_gamma(color, if resp.hovered() { 0.43 } else { 0.22 }),
                );
                if tile.width() > 38. && tile.height() > 25. {
                    let painter = ui.painter_at(tile.shrink(4.));
                    painter.text(
                        tile.min + vec2(7., 5.),
                        Align2::LEFT_TOP,
                        title,
                        FontId::proportional(14.),
                        p.fg,
                    );
                    if tile.height() > 47. {
                        painter.text(
                            tile.min + vec2(7., 26.),
                            Align2::LEFT_TOP,
                            info,
                            FontId::proportional(12.),
                            p.fg,
                        );
                    }
                }
                if resp.clicked()
                    && let Some(entry) = e.filter(|x| x.directory)
                {
                    next = Some(entry.path.clone());
                }
            }
        }
        ScrollArea::vertical()
            .max_height(200.)
            .show_rows(ui, 22., rows.len(), |ui, range| {
                for entry in &rows[range] {
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{:>9.1} MiB", entry.bytes as f64 / 1048576.));
                        if entry.directory {
                            if ui.link(&entry.name).clicked() {
                                next = Some(entry.path.clone());
                            }
                        } else {
                            ui.add(Label::new(&entry.name).truncate())
                                .on_hover_text(&entry.path);
                        }
                    });
                }
            });
        next
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proportional_nonoverlapping_tiles() {
        let mut tiles = Vec::new();
        layout(
            Rect::from_min_size(Pos2::ZERO, vec2(100., 50.)),
            &[5., 3., 2.],
            &mut tiles,
        );
        for (i, t) in tiles.iter().enumerate() {
            assert!((t.area() - [2500., 1500., 1000.][i]).abs() < 0.1);
            for other in &tiles[..i] {
                assert!(t.intersect(*other).area() <= 0.);
            }
        }
    }
}
