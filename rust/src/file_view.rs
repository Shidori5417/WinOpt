use crate::{
    cleanup_report::size,
    disk_map::Map,
    file_report::{Report, Row},
    jobs::Job,
    panels::{fold, pick, save_path},
    theme::*,
};
use eframe::egui::*;
use std::{
    cmp::Reverse,
    ops::Range,
    path::Path,
    sync::{Arc, mpsc},
    time::Duration,
};

const PAGE: usize = 200;
const CATEGORIES: [(&str, &str); 7] = [
    ("", "Tüm dosyalar"),
    ("video", "Video"),
    ("audio", "Ses"),
    ("image", "Görsel"),
    ("archive", "Arşiv"),
    ("document", "Belge"),
    ("other", "Diğer"),
];
const ORDERS: &[&str] = &["En büyük", "En küçük", "En yeni", "En eski", "Uzantı"];
const DUP_ORDERS: &[&str] = &["Fazladan alan", "Kopya sayısı", "Dosya adı"];

fn relative<'a>(root: &str, f: &'a Row) -> &'a str {
    Path::new(&f.path)
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .unwrap_or(&f.path)
}
fn name(f: &Row) -> &str {
    Path::new(&f.path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&f.path)
}
fn date(f: &Row) -> String {
    let secs = (f.modified / 10_000_000) as i64 - 11_644_473_600;
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}
fn extra(rows: &[Row]) -> u64 {
    rows[0].bytes.saturating_mul((rows.len() - 1) as u64)
}
fn summary(rows: &[Row]) -> String {
    format!(
        "{} kopya • Her biri {} • Fazladan {}",
        rows.len(),
        size(rows[0].bytes),
        size(extra(rows))
    )
}
fn review(rows: &[Row], keep: usize) -> Option<String> {
    if rows.len() < 2
        || keep >= rows.len()
        || rows[0].group == 0
        || rows.iter().any(|r| r.group != rows[0].group)
    {
        return None;
    }
    let detail = |f: &Row| format!("{}   {}", date(f), f.path);
    let others = rows
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != keep)
        .map(|(_, r)| detail(r))
        .collect::<Vec<_>>()
        .join("\r\n");
    Some(format!(
        "WinOpt • Yinelenen dosyalar\r\n{}\r\nTarama sonrasında dosyalar değişmiş olabilir. Bu liste dosyaları değiştirmez.\r\n\r\nKorunacak kopya\r\n{}\r\n\r\nİncelenecek diğer kopyalar\r\n{others}",
        summary(rows),
        detail(&rows[keep])
    ))
}

#[derive(Default, Clone, PartialEq)]
struct Query {
    term: String,
    category: usize,
    order: usize,
}
#[derive(Default)]
struct Matches {
    ranges: Vec<Range<usize>>,
    bytes: u64,
}
fn filter(rows: &[Row], dupes: bool, q: &Query) -> Matches {
    let mut result = Matches::default();
    let term = fold(q.term.trim());
    let category = CATEGORIES[q.category].0;
    let mut start = 0;
    while start < rows.len() {
        let mut end = start + 1;
        if dupes {
            while end < rows.len() && rows[end].group == rows[start].group {
                end += 1;
            }
        }
        let group = &rows[start..end];
        if group.iter().any(|r| {
            (category.is_empty() || r.category == category)
                && (term.is_empty() || fold(if dupes { &r.path } else { name(r) }).contains(&term))
        }) {
            result.bytes =
                result
                    .bytes
                    .saturating_add(if dupes { extra(group) } else { group[0].bytes });
            result.ranges.push(start..end);
        }
        start = end;
    }
    let ranges = &mut result.ranges;
    // The CLI already orders by descending bytes or redundant bytes.
    match (dupes, q.order) {
        (true, 1) => ranges.sort_by_key(|g| Reverse((g.len(), extra(&rows[g.clone()])))),
        (true, 2) => ranges.sort_by_cached_key(|g| fold(name(&rows[g.start]))),
        (false, 1) => ranges.sort_by_key(|g| rows[g.start].bytes),
        (false, 2) => ranges.sort_by_key(|g| Reverse(rows[g.start].modified)),
        (false, 3) => ranges.sort_by_key(|g| rows[g.start].modified),
        (false, 4) => ranges.sort_by_cached_key(|g| {
            Path::new(&rows[g.start].path)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        }),
        _ => {}
    }
    result
}
fn csv(path: &str, data: &Report, visible: &Matches) -> Result<String, String> {
    if !Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
    {
        return Err("Yeni bir .csv dosyası seçin.".into());
    }
    let file = std::fs::File::create_new(path).map_err(|e| e.to_string())?;
    let mut w = csv::Writer::from_writer(file);
    w.write_record([
        "Group",
        "Path",
        "Bytes",
        "Category",
        "ModifiedWindowsFileTime",
    ])
    .map_err(|e| e.to_string())?;
    for range in &visible.ranges {
        for f in &data.files[range.clone()] {
            w.serialize((f.group, &f.path, f.bytes, &f.category, f.modified))
                .map_err(|e| e.to_string())?;
        }
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(format!("CSV kaydedildi • {path}"))
}
type Answer = Result<(Arc<Report>, Arc<Matches>), String>;
struct Worker {
    tx: mpsc::Sender<Query>,
    rx: mpsc::Receiver<(Query, Answer)>,
}
impl Worker {
    fn new(ctx: Context, raw: String, dupes: bool) -> Self {
        let (tx, queries) = mpsc::channel::<Query>();
        let (results, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let data = serde_json::from_str::<Report>(&raw)
                .map(Arc::new)
                .map_err(|e| {
                    format!("Tarama sonucu okunamadı. Daha küçük bir klasör deneyin. {e}")
                });
            drop(raw);
            while let Ok(mut q) = queries.recv() {
                if !q.term.is_empty() {
                    while let Ok(next) = queries.recv_timeout(Duration::from_millis(180)) {
                        q = next;
                    }
                }
                let response = data
                    .as_ref()
                    .map(|d| (d.clone(), Arc::new(filter(&d.files, dupes, &q))))
                    .map_err(Clone::clone);
                if results.send((q, response)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { tx, rx }
    }
}

#[derive(Default)]
pub struct Explorer {
    minimum: u64,
    pub path: String,
    root: String,
    query: Query,
    worker: Option<Worker>,
    data: Arc<Report>,
    visible: Arc<Matches>,
    dupes: bool,
    pending: bool,
    page: usize,
    group: usize,
    keep: Option<usize>,
    map: Option<Map>,
    message: Option<Result<String, String>>,
}
impl Explorer {
    pub fn drop_path(&mut self, path: &Path) {
        self.clear();
        self.path = path.to_string_lossy().into_owned();
    }
    #[cfg(feature = "image")]
    pub fn ready(&self) -> bool {
        !self.pending && (self.worker.is_some() || self.message.is_some())
    }

    fn clear(&mut self) {
        self.worker = None;
        self.pending = false;
        self.query = Query::default();
        self.data = Default::default();
        self.visible = Default::default();
        self.map = None;
        self.message = None;
        self.keep = None;
        self.page = 0;
        self.group = 0;
    }
    pub fn receive(
        &mut self,
        ctx: &Context,
        args: &[String],
        write: bool,
        r: Result<String, String>,
    ) {
        if write {
            self.message = Some(r);
            return;
        }
        self.clear();
        let raw = match r {
            Ok(s) => s,
            Err(e) => {
                self.message = Some(Err(e));
                return;
            }
        };
        match args.get(1).map(String::as_str) {
            Some("--large" | "--duplicates") => {
                self.root = args.get(2).cloned().unwrap_or_default();
                self.dupes = args.get(1).is_some_and(|s| s == "--duplicates");
                self.worker = Some(Worker::new(ctx.clone(), raw, self.dupes));
                self.update_query();
            }
            Some("--map") => {
                let root = args.get(2).map(String::as_str).unwrap_or_default();
                self.map = Map::parse(root, &raw);
                if self.map.is_none() {
                    self.message = Some(Err("Alan haritası okunamadı.".into()));
                }
            }
            _ => self.message = Some(Ok(raw)),
        }
    }
    fn update_query(&mut self) {
        self.pending = true;
        self.page = 0;
        self.group = 0;
        self.keep = None;
        if let Some(worker) = &self.worker {
            let _ = worker.tx.send(self.query.clone());
        }
    }
    fn poll(&mut self) {
        if let Some(w) = &self.worker {
            loop {
                match w.rx.try_recv() {
                    Ok((q, answer)) if q == self.query => {
                        self.pending = false;
                        match answer {
                            Ok((data, visible)) => {
                                self.data = data;
                                self.visible = visible;
                            }
                            Err(e) => {
                                self.clear();
                                self.message = Some(Err(e));
                                return;
                            }
                        }
                    }
                    Ok(_) => continue,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.clear();
                        self.message = Some(Err("Liste oluşturulamadı.".into()));
                        return;
                    }
                }
            }
        }
    }
    fn scan(&mut self, ctx: &Context, mode: &str) -> Job {
        self.clear();
        let mut args = vec!["storage".into()];
        if !mode.is_empty() {
            args.push(mode.into());
        }
        if matches!(mode, "--large" | "--duplicates" | "--map") {
            args.extend([self.path.trim().into(), "--json".into()]);
            if self.minimum > 0 {
                args.extend(["--min-mib".into(), self.minimum.to_string()]);
            }
        }
        if mode == "--browsers" {
            args.push("--details".into());
        }
        Job::new(ctx, args, false)
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Job> {
        self.poll();
        let mut job = None;
        ui.label(bold("Depolama", 28.));
        ui.add_enabled_ui(!busy, |ui| {
            let previous = self.path.clone();
            let old_minimum = self.minimum;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.path)
                        .hint_text("Yerel bir klasör seçin")
                        .desired_width((ui.available_width() - 395.).max(195.))
                        .margin(7),
                );
                if p.button(ui, "Klasör seç", false).clicked()
                    && let Some(path) = pick(true)
                {
                    self.path = path;
                }
                if ui.button("Üst klasör").clicked()
                    && let Some(path) = Path::new(&self.path).parent()
                {
                    self.path = path.display().to_string();
                }
                ComboBox::from_id_salt("storage_limit")
                    .width(138.)
                    .selected_text(match self.minimum {
                        0 => "Tüm boyutlar".into(),
                        1024 => "En az 1 GiB".into(),
                        n => format!("En az {n} MiB"),
                    })
                    .show_ui(ui, |ui| {
                        for (n, title) in [
                            (0, "Tüm boyutlar"),
                            (1, "1 MiB"),
                            (100, "100 MiB"),
                            (500, "500 MiB"),
                            (1024, "1 GiB"),
                        ] {
                            ui.selectable_value(&mut self.minimum, n, title);
                        }
                    });
            });
            if previous != self.path || old_minimum != self.minimum {
                self.clear();
            }
            ui.horizontal_wrapped(|ui| {
                for (label, mode) in [
                    ("Büyük dosyalar", "--large"),
                    ("Kopyalar", "--duplicates"),
                    ("Alan haritası", "--map"),
                    ("Tara", ""),
                    ("Tarayıcılar", "--browsers"),
                    ("Geçmiş", "--history"),
                ] {
                    let enabled = !matches!(mode, "--large" | "--duplicates" | "--map")
                        || !self.path.trim().is_empty();
                    if ui.add_enabled(enabled, Button::new(label)).clicked() {
                        job = Some(self.scan(ui.ctx(), mode));
                    }
                }
            });
        });
        if let Some(msg) = &self.message {
            ScrollArea::both()
                .id_salt("disk-status")
                .max_height(if self.worker.is_some() { 70. } else { 350. })
                .show(ui, |ui| {
                    match msg {
                        Ok(s) => ui.label(s.trim()),
                        Err(e) => ui.colored_label(p.warn, e.trim()),
                    };
                });
        }
        if let Some(map) = &self.map {
            ui.add(TextEdit::singleline(&mut self.query.term).hint_text("Haritada ara"));
            if let Some(folder) = map.show(ui, p, &self.query.term)
                && !busy
            {
                self.path = folder;
                job = Some(self.scan(ui.ctx(), "--map"));
            }
        } else if self.worker.is_some() {
            ui.add_enabled_ui(!busy, |ui| {
                if let Some(export) = self.results(ui, p) {
                    job = Some(export);
                }
            });
        } else if !busy && job.is_none() && self.message.is_none() {
            ui.colored_label(p.muted,"Boyutları karşılaştırmak veya aynı içeriğe sahip dosyaları bulmak için klasör seçin. Tarama dosyaları değiştirmez.");
        }
        job
    }
    fn results(&mut self, ui: &mut Ui, p: Palette) -> Option<Job> {
        let mut job = None;
        ui.separator();
        ui.add(Label::new(bold(
            if self.dupes {
                "Yinelenen dosyalar"
            } else {
                "Büyük dosyalar"
            },
            19.,
        )));
        ui.add(Label::new(RichText::new(&self.root).color(p.muted)).truncate())
            .on_hover_text(&self.root);
        let old = self.query.clone();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.query.term)
                    .desired_width(190.)
                    .margin(7)
                    .hint_text(if self.dupes {
                        "Kopya yolunda ara"
                    } else {
                        "Dosya adında ara"
                    }),
            );
            ComboBox::from_id_salt("files-category")
                .selected_text(CATEGORIES[self.query.category].1)
                .show_ui(ui, |ui| {
                    for (i, (_, title)) in CATEGORIES.iter().enumerate() {
                        ui.selectable_value(&mut self.query.category, i, *title);
                    }
                });
            let orders = if self.dupes { DUP_ORDERS } else { ORDERS };
            ComboBox::from_id_salt("files-order")
                .width(135.)
                .selected_text(orders[self.query.order])
                .show_ui(ui, |ui| {
                    for (i, title) in orders.iter().enumerate() {
                        ui.selectable_value(&mut self.query.order, i, *title);
                    }
                });
        });
        if old != self.query {
            self.update_query();
        }
        if self.pending {
            ui.spinner();
            ui.label("Liste hazırlanıyor…");
            return None;
        }
        let count = self.visible.ranges.len();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                p.accent,
                if self.dupes {
                    format!(
                        "{count} grup  ·  {} fazladan alan",
                        size(self.visible.bytes)
                    )
                } else {
                    format!("{count} dosya  ·  {}", size(self.visible.bytes))
                },
            );
            ui.colored_label(
                p.muted,
                format!("{} atlandı", self.data.skipped + self.data.unreadable),
            );
            if ui
                .add_enabled(count > 0, Button::new("CSV kaydet"))
                .clicked()
                && let Some(path) = save_path("csv")
            {
                let data = self.data.clone();
                let visible = self.visible.clone();
                job = Some(Job::spawn(
                    ui.ctx(),
                    vec!["storage".into(), "--export".into()],
                    true,
                    move |_, _| csv(&path, &data, &visible),
                ));
            }
        });
        if count == 0 {
            ui.label("Eşleşme yok.");
            return job;
        }
        if self.dupes {
            if let Some(txt) = self.duplicates(ui, p) {
                job = Some(txt);
            }
        } else {
            self.large(ui, p);
        }
        job
    }
    fn large(&mut self, ui: &mut Ui, p: Palette) {
        let count = self.visible.ranges.len();
        let pages = count.div_ceil(PAGE);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.page > 0, Button::new("Önceki"))
                .clicked()
            {
                self.page -= 1;
            }
            if ui
                .add_enabled(self.page + 1 < pages, Button::new("Sonraki"))
                .clicked()
            {
                self.page += 1;
            }
            ui.label(format!(
                "{}–{}  /  {count}",
                self.page * PAGE + 1,
                ((self.page + 1) * PAGE).min(count)
            ));
        });
        let start = self.page * PAGE;
        let page = &self.visible.ranges[start..(start + PAGE).min(count)];
        ScrollArea::vertical()
            .id_salt(("large", self.page))
            .max_height(height(ui))
            .show_rows(ui, 52., page.len(), |ui, range| {
                for g in &page[range] {
                    let f = &self.data.files[g.start];
                    ui.horizontal(|ui| {
                        if ui.small_button("Yolu kopyala").clicked() {
                            ui.ctx().copy_text(f.path.clone());
                            self.message = Some(Ok("Yol kopyalandı.".into()));
                        }
                        ui.colored_label(p.accent, size(f.bytes));
                        ui.colored_label(p.muted, date(f));
                        ui.add(Label::new(bold(name(f), 15.)).truncate())
                            .on_hover_text(&f.path);
                    });
                    ui.add(Label::new(relative(&self.root, f)).truncate())
                        .on_hover_text(&f.path);
                }
            });
    }
    fn duplicates(&mut self, ui: &mut Ui, p: Palette) -> Option<Job> {
        let mut job = None;
        let h = height(ui);
        ui.columns(2, |cols| {
            let left = &mut cols[0];
            left.label(bold("Dosya grupları", 16.));
            ScrollArea::vertical()
                .id_salt("groups")
                .max_height(h)
                .show_rows(left, 52., self.visible.ranges.len(), |ui, range| {
                    for i in range {
                        let rows = &self.data.files[self.visible.ranges[i].clone()];
                        if ui
                            .add(Button::selectable(self.group == i, name(&rows[0])).truncate())
                            .clicked()
                        {
                            self.group = i;
                            self.keep = None;
                        }
                        ui.colored_label(
                            p.muted,
                            format!("{} kopya  ·  {} fazla", rows.len(), size(extra(rows))),
                        );
                    }
                });
            let right = &mut cols[1];
            let rows = &self.data.files[self.visible.ranges[self.group].clone()];
            right.label(bold("Korunacak kopyayı seçin", 16.));
            right.colored_label(p.muted, "Yalnızca rapora işaretlenir. Dosyalar silinmez.");
            if right
                .add_enabled(self.keep.is_some(), Button::new("TXT raporu kaydet"))
                .clicked()
                && let Some(index) = self.keep
                && let Some(path) = save_path("txt")
                && let Some(body) = review(rows, index)
            {
                job = Some(Job::save_text(right.ctx(), path, body));
            }
            ScrollArea::vertical()
                .id_salt(("copies", self.group))
                .max_height((h - 75.).max(165.))
                .show_rows(right, 52., rows.len(), |ui, range| {
                    for i in range {
                        let f = &rows[i];
                        ui.radio_value(
                            &mut self.keep,
                            Some(i),
                            format!("{}   ·   {}", date(f), size(f.bytes)),
                        );
                        ui.add(Label::new(relative(&self.root, f)).truncate())
                            .on_hover_text(&f.path);
                    }
                });
        });
        job
    }
}
fn height(ui: &Ui) -> f32 {
    (ui.clip_rect().bottom() - ui.cursor().top() - 54.).max(235.)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows() -> Vec<Row> {
        ["C:/İş/rapor.pdf", "C:/Yedek/kopya.zip", "C:/Notlar/son.txt"]
            .iter()
            .enumerate()
            .map(|(i, path)| Row {
                path: path.to_string(),
                bytes: if i == 2 { 2 } else { 42 },
                category: if i == 1 { "archive" } else { "document" }.into(),
                modified: 133_000_000_000_000_000 + i as u64,
                group: if i == 2 { 2 } else { 1 },
            })
            .collect()
    }
    #[test]
    fn dropping_a_folder_invalidates_previous_selection() {
        let mut view = Explorer {
            keep: Some(0),
            page: 3,
            group: 1,
            ..Default::default()
        };
        view.drop_path(Path::new("C:/Arşiv"));
        assert_eq!(view.path, "C:/Arşiv");
        assert_eq!((view.keep, view.page, view.group), (None, 0, 0));
    }
    #[test]
    fn path_match_keeps_entire_group_but_file_search_uses_names() {
        let rows = rows();
        let q = Query {
            term: "YEDEK".into(),
            ..Default::default()
        };
        assert_eq!(filter(&rows, false, &q).bytes, 0);
        let m = filter(&rows, true, &q);
        assert_eq!(m.ranges.len(), 1);
        assert_eq!(m.ranges[0], 0..2);
        assert_eq!(m.bytes, 42);
        let q = Query {
            category: 5,
            order: 2,
            ..Default::default()
        };
        let m = filter(&rows, false, &q);
        assert_eq!(m.ranges, [2..3, 0..1]);
        assert_eq!(m.bytes, 44);
    }
    #[test]
    fn review_requires_a_member_and_preserves_order() {
        let rows = rows();
        assert!(review(&rows, 0).is_none());
        assert!(review(&rows[..2], 2).is_none());
        let s = review(&rows[..2], 1).unwrap();
        assert!(s.contains("Korunacak kopya\r\n"));
        assert!(s.find("kopya.zip") < s.find("rapor.pdf"));
    }
    #[test]
    fn export_only_visible_rows_and_refuse_overwrite() {
        let path = std::env::temp_dir().join(format!("winopt-files-{}.csv", std::process::id()));
        let out = path.to_str().unwrap();
        let data = Report {
            files: rows(),
            ..Default::default()
        };
        let m = filter(
            &data.files,
            false,
            &Query {
                term: "rapor".into(),
                ..Default::default()
            },
        );
        csv(out, &data, &m).unwrap();
        assert!(csv(out, &data, &m).is_err());
        let raw = std::fs::read_to_string(out).unwrap();
        std::fs::remove_file(out).unwrap();
        assert_eq!(raw.lines().count(), 2);
        assert!(raw.contains("İş/rapor.pdf"));
    }
}
