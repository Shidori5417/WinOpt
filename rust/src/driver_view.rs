//! Separate inventory and Windows Update state. Filtered rows retain the
//! original item index, never an identity parsed from a display label.
use crate::{
    driver_model::{Driver, Update, inf},
    panels::{fold, pick},
    theme::*,
};
use eframe::egui::*;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtered_selection_keeps_exact_identity_and_expires() {
        let mut view = Drivers::default();
        let args = view.read("");
        let record = |name: &str, inf: &str| serde_json::json!({"name":name,"inf":inf,"category":"NET","provider":"Üretici","version":"1","date":"","signed":true});
        let data = [
            record("Ses", "audio.inf"),
            record("İletişim", "oem7.inf"),
            record("Diğer", "OEM7.INF"),
        ];
        view.receive(&args, Ok(serde_json::to_string(&data).unwrap()));
        assert_eq!(view.packages, 1);
        view.selected = Some(0);
        assert!(view.backup("target".into()).is_none());
        view.search = "iletişim".into();
        view.oem_only = true;
        view.filter();
        assert_eq!(view.visible, [1]);
        assert!(view.selected.is_none());
        view.selected = Some(1);
        let Some(Action::Confirm { args: command, .. }) = view.backup("target".into()) else {
            panic!()
        };
        assert_eq!(command[2], "oem7.inf");
        assert_eq!(command[5], view.rows[1].fingerprint());
        view.receive(&args, Err("WMI".into()));
        assert!(view.selected.is_none() && view.visible.is_empty());
    }
    #[test]
    fn offers_must_be_unique_allowed_and_current() {
        let mut view = Drivers::default();
        let args = view.read("--cached");
        let offer = |allowed| Update {
            key: "id:7".into(),
            title: "test".into(),
            allowed,
        };
        view.receive(&args, Ok(serde_json::to_string(&[offer(false)]).unwrap()));
        view.offer = Some(0);
        assert!(view.install().is_none());
        view.updates = Some(vec![offer(true), offer(true)]);
        assert!(view.install().is_none());
        view.updates = Some(vec![offer(true)]);
        assert!(matches!(view.install(), Some(Action::Confirm { .. })));
        view.read("--cached");
        assert!(view.install().is_none());
    }
}

pub enum Action {
    Read(&'static str),
    Confirm {
        label: String,
        args: Vec<String>,
        details: String,
    },
}
#[derive(Default)]
pub struct Drivers {
    rows: Vec<Driver>,
    keys: Vec<String>,
    visible: Vec<usize>,
    selected: Option<usize>,
    search: String,
    oem_only: bool,
    packages: usize,
    signed: usize,
    updates: Option<Vec<Update>>,
    offer: Option<usize>,
    update_tab: bool,
    cached: bool,
    pub refresh: bool,
    inventory_error: Option<String>,
    status: Option<Result<String, String>>,
}
fn signature(d: &Driver) -> &'static str {
    match d.signed {
        Some(true) => "İmzalı",
        Some(false) => "İmzasız",
        None => "İmza bilinmiyor",
    }
}
fn describe(d: &Driver) -> String {
    format!(
        "{} • {} • {} • {} • {} • {} • {}",
        d.name,
        d.provider,
        d.category,
        d.version,
        d.inf,
        d.date,
        signature(d)
    )
}
impl Drivers {
    pub fn read(&mut self, flag: &str) -> Vec<String> {
        let mut args = vec!["drivers".into()];
        if flag.is_empty() {
            self.refresh = false;
            self.inventory_error = None;
            self.selected = None;
        } else {
            self.updates = None;
            self.offer = None;
            self.cached = flag == "--cached";
            self.update_tab = true;
            args.push(flag.into());
        }
        self.status = None;
        args.push("--json".into());
        args
    }
    pub fn receive(&mut self, args: &[String], result: Result<String, String>) {
        match args.get(1).map(String::as_str) {
            Some("--json") => {
                self.selected = None;
                self.rows.clear();
                self.inventory_error = None;
                match result.and_then(|s| {
                    serde_json::from_str::<Vec<Driver>>(&s).map_err(|e| e.to_string())
                }) {
                    Ok(rows) => self.rows = rows,
                    Err(e) => self.inventory_error = Some(e),
                }
                self.keys = self.rows.iter().map(|d| fold(&describe(d))).collect();
                self.packages = self
                    .rows
                    .iter()
                    .filter(|d| inf(&d.inf))
                    .map(|d| d.inf.to_ascii_lowercase())
                    .collect::<BTreeSet<_>>()
                    .len();
                self.signed = self.rows.iter().filter(|d| d.signed == Some(true)).count();
                self.filter();
            }
            Some("--scan" | "--cached") => {
                self.offer = None;
                match result.and_then(|s| {
                    serde_json::from_str::<Vec<Update>>(&s).map_err(|e| e.to_string())
                }) {
                    Ok(rows) => self.updates = Some(rows),
                    Err(e) => {
                        self.updates = None;
                        self.status = Some(Err(e))
                    }
                }
            }
            Some("--install") => {
                self.offer = None;
                self.updates = None;
                if result.is_ok() {
                    self.refresh = true;
                }
                self.status = Some(result);
            }
            _ => self.status = Some(result),
        }
    }
    fn filter(&mut self) {
        self.selected = None;
        let q = fold(self.search.trim());
        self.visible = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, d)| (!self.oem_only || inf(&d.inf)) && self.keys[*i].contains(&q))
            .map(|(i, _)| i)
            .collect();
    }
    fn backup(&self, folder: String) -> Option<Action> {
        let i = self.selected?;
        let d = self.rows.get(i)?;
        if !self.visible.contains(&i) || !inf(&d.inf) {
            return None;
        }
        Some(Action::Confirm {
            label: "Sürücü paketini yedekle".into(),
            details: format!("{}\nHedef klasör • {folder}", describe(d)),
            args: vec![
                "drivers".into(),
                "--export".into(),
                d.inf.clone(),
                folder,
                "--expected".into(),
                d.fingerprint(),
                "--yes".into(),
            ],
        })
    }
    fn install(&self) -> Option<Action> {
        let offers = self.updates.as_ref()?;
        let item = offers.get(self.offer?)?;
        if !item.allowed
            || offers
                .iter()
                .filter(|o| o.key.eq_ignore_ascii_case(&item.key))
                .count()
                != 1
        {
            return None;
        }
        Some(Action::Confirm {
            label: "Sürücü güncellemesini kur".into(),
            details: format!(
                "{}\nWindows Update üzerinden indirilecek. Kurulumdan sonra yeniden başlatma gerekebilir.",
                item.title
            ),
            args: vec![
                "drivers".into(),
                "--install".into(),
                item.key.clone(),
                "--yes".into(),
            ],
        })
    }
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        admin: bool,
        busy: bool,
        auto: &mut bool,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(bold("Sürücüler", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if p.button(ui, "Güncelleme ara", true)
                        .on_hover_text("Windows Update’e bağlanır. Kurulum yapmaz.")
                        .clicked()
                    {
                        action = Some(Action::Read("--scan"))
                    }
                    if p.button(ui, "Yenile", false)
                        .on_hover_text("Yüklü aygıtları yeniden tara")
                        .clicked()
                    {
                        self.update_tab = false;
                        action = Some(Action::Read(""));
                    }
                });
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.update_tab, false, "Yüklü sürücüler");
            let caption = self.updates.as_ref().map_or_else(
                || "Windows Update".into(),
                |r| format!("Windows Update ({})", r.len()),
            );
            ui.selectable_value(&mut self.update_tab, true, caption);
            ui.checkbox(auto, "Açılışta güncelleme ara")
                .on_hover_text("Sürücüler ekranı açıldığında Windows Update’e bağlanır.");
        });
        if let Some(result) = &self.status {
            match result {
                Ok(s) => {
                    ui.colored_label(p.green, s);
                }
                Err(e) => {
                    ui.colored_label(p.warn, e);
                }
            }
        }
        if self.update_tab {
            self.offers(ui, p, busy, admin).or(action)
        } else {
            if let Some(e) = &self.inventory_error {
                ui.colored_label(p.warn, e);
            }
            self.inventory(ui, p, busy, admin).or(action)
        }
    }
    fn inventory(&mut self, ui: &mut Ui, p: Palette, busy: bool, admin: bool) -> Option<Action> {
        let mut action = None;
        ui.add_space(3.);
        ui.columns(3, |cols| {
            for (col, (label, n, color)) in cols.iter_mut().zip([
                ("Aygıt kaydı", self.rows.len(), p.accent),
                ("İmzalı sürücü", self.signed, p.green),
                ("OEM paketi", self.packages, p.purple),
            ]) {
                p.card().inner_margin(13).show(col, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(bold(n.to_string(), 23.).color(color));
                        ui.label(bold(label, 14.));
                    });
                });
            }
        });
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width((ui.available_width() - 300.).max(165.))
                        .hint_text("Aygıt, sınıf, üretici, INF veya sürüm ara"),
                )
                .changed();
            changed |= ui.checkbox(&mut self.oem_only, "Yedeklenebilir").changed();
            if ui.small_button("Temizle").clicked() {
                self.search.clear();
                self.oem_only = false;
                changed = true
            }
        });
        if changed {
            self.filter()
        }
        let compact = ui.available_width() < 760.;
        p.card().inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    bold(
                        format!("{} / {} kayıt", self.visible.len(), self.rows.len()),
                        13.,
                    )
                    .color(p.muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let enabled = admin
                        && !busy
                        && self
                            .selected
                            .and_then(|i| self.rows.get(i))
                            .is_some_and(|d| inf(&d.inf));
                    if ui
                        .add_enabled(enabled, Button::new("Paketi yedekle"))
                        .on_disabled_hover_text("Yönetici olarak açın ve bir OEM paketi seçin.")
                        .clicked()
                        && let Some(folder) = pick(true)
                    {
                        action = self.backup(folder)
                    }
                });
            });
            let widths = if compact {
                [0.49, 0.30, 0.21, 0.0]
            } else {
                [0.43, 0.24, 0.18, 0.15]
            };
            let heading = |ui: &mut Ui| {
                let w = ui.available_width() - 18.;
                let (r, _) = ui.allocate_exact_size(vec2(w, 20.), Sense::hover());
                let mut x = r.left() + 8.;
                for (name, part) in ["AYGIT / SINIF", "ÜRETİCİ", "SÜRÜM", "INF"]
                    .iter()
                    .zip(widths)
                {
                    if part > 0. {
                        ui.painter().text(
                            pos2(x, r.center().y),
                            Align2::LEFT_CENTER,
                            name,
                            FontId::proportional(12.),
                            p.muted,
                        );
                    }
                    x += w * part;
                }
            };
            heading(ui);
            if self.visible.is_empty() {
                ui.colored_label(
                    p.muted,
                    if busy {
                        "Sürücüler okunuyor…"
                    } else {
                        "Eşleşen sürücü yok."
                    },
                );
            }
            let height = (ui.available_height() - 100.).clamp(210., 395.);
            ScrollArea::vertical()
                .id_salt("driver-list")
                .auto_shrink([false, true])
                .max_height(height)
                .show_rows(ui, 45., self.visible.len(), |ui, range| {
                    for index in range {
                        let i = self.visible[index];
                        let d = &self.rows[i];
                        let w = ui.available_width() - 18.;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 45.), Sense::click());
                        let selected = self.selected == Some(i);
                        if selected || resp.hovered() {
                            ui.painter().rect_filled(r, 6, p.sub);
                        }
                        if selected {
                            ui.painter().rect_filled(
                                Rect::from_min_size(r.min, vec2(3., r.height())),
                                3,
                                p.accent,
                            );
                        }
                        let mut x = r.left() + 8.;
                        let sig = signature(d);
                        let labels = [
                            (&d.name, &d.category),
                            (&d.provider, &d.inf),
                            (&d.version, &d.date),
                            (&d.inf, &d.inf),
                        ];
                        for (j, ((value, sub), part)) in labels.into_iter().zip(widths).enumerate()
                        {
                            if part == 0. {
                                continue;
                            }
                            let width = w * part;
                            let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(
                                Rect::from_min_size(pos2(x, r.top()), vec2(width - 13., 45.)),
                            ));
                            let line = |y, text: &str, size, color| {
                                let mut job = text::LayoutJob::simple_singleline(
                                    text.into(),
                                    FontId::proportional(size),
                                    color,
                                );
                                job.wrap = text::TextWrapping::truncate_at_width(width - 13.);
                                let galley = paint.layout_job(job);
                                paint.galley(
                                    pos2(x, r.top() + y - galley.size().y * 0.5),
                                    galley,
                                    color,
                                );
                            };
                            line(
                                12.,
                                value,
                                14.,
                                if j == 0 && selected { p.accent } else { p.fg },
                            );
                            if j == 3 || compact && j == 2 {
                                line(
                                    33.,
                                    sig,
                                    12.,
                                    if d.signed == Some(true) {
                                        p.green
                                    } else {
                                        p.warn
                                    },
                                )
                            } else if j != 1 || compact {
                                line(33., sub, 12., p.muted)
                            }
                            x += width;
                        }
                        if resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(describe(d))
                            .clicked()
                        {
                            self.selected = Some(i)
                        }
                    }
                });
        });
        if let Some(d) = self.selected.and_then(|i| self.rows.get(i)) {
            ui.label(describe(d));
            if !inf(&d.inf) {
                ui.colored_label(p.muted, "Yalnızca OEM paketleri dışa aktarılabilir.");
            }
        } else {
            ui.colored_label(
                p.muted,
                "Ayrıntılar için bir aygıt seçin. OEM yedeklemesi yönetici izni gerektirir.",
            );
        }
        action
    }
    fn offers(&mut self, ui: &mut Ui, p: Palette, busy: bool, admin: bool) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy, Button::new("Önbelleği oku"))
                .on_hover_text("Çevrimdışı teklifleri listele")
                .clicked()
            {
                action = Some(Action::Read("--cached"))
            }
            if let Some(items) = &self.updates {
                ui.colored_label(
                    p.muted,
                    format!(
                        "{} • {} teklif",
                        if self.cached {
                            "Önbellek"
                        } else {
                            "Windows Update"
                        },
                        items.len()
                    ),
                );
            }
        });
        let Some(offers) = &self.updates else {
            if !busy {
                ui.label("Önbelleği okuyun veya güncel sürücü tekliflerini arayın.");
            }
            return action;
        };
        if offers.is_empty() {
            ui.label("Sürücü güncellemesi bulunamadı.");
        }
        for (i, item) in offers.iter().enumerate() {
            p.card().inner_margin(12).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.radio_value(&mut self.offer,Some(i),&item.title);
            if item.allowed{ui.colored_label(p.green,"Kurulabilir");}else{ui.colored_label(p.warn,"Lisans veya kullanıcı etkileşimi gerekiyor. İsteğe bağlı güncellemeleri açın.");}
            ui.small(&item.key);
        });
        }
        if !offers.is_empty() {
            let install = self.install();
            if ui
                .add_enabled(
                    !busy && admin && install.is_some(),
                    Button::new("Seçileni indir ve kur"),
                )
                .clicked()
            {
                action = install
            }
            if !admin {
                ui.colored_label(p.muted, "Kurulum için yönetici izni gerekir.");
            }
        }
        action
    }
}
