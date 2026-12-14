use crate::{jobs::Job, maintenance::TASKS, theme::*};
use eframe::egui::*;
use serde::Deserialize;

pub enum Action {
    Confirm(String, Vec<String>, String),
    Open(usize),
    Refresh,
}
#[derive(Default)]
pub struct Tools {
    selected: usize,
    pub refresh: bool,
    points: Option<Result<Vec<Point>, String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Point {
    sequence_number: u32,
    description: Option<String>,
    creation_time: Option<String>,
}
impl Point {
    fn date(&self) -> String {
        self.creation_time
            .as_deref()
            .and_then(|s| s.get(..14))
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y%m%d%H%M%S").ok())
            .map(|d| d.format("%d.%m.%Y  •  %H:%M").to_string())
            .unwrap_or_else(|| "Tarih bilinmiyor".into())
    }
}
impl Tools {
    pub fn receive(&mut self, result: Result<String, String>) {
        self.points = Some(result.and_then(|raw| {
            serde_json::from_str(&raw).map_err(|e| format!("Kurtarma listesi okunamadı. {e}"))
        }));
    }
    pub fn repair(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        admin: bool,
        busy: bool,
        active: Option<&Job>,
    ) -> Option<Action> {
        let mut action = None;
        ui.label(bold("Windows onarımı", 28.));
        ui.colored_label(
            p.muted,
            "Windows bileşen deposunu ve korunan sistem dosyalarını denetleyin.",
        );
        if let Some(job) = active {
            p.card().inner_margin(14).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(bold(TASKS[self.selected].title, 17.));
                    let seconds = job.start.elapsed().as_secs();
                    ui.colored_label(p.muted, format!("{} dk {} sn", seconds / 60, seconds % 60));
                });
                if let Some(value) = job.progress() {
                    ui.add(ProgressBar::new(value as f32 / 100.).show_percentage());
                } else {
                    ui.label("Windows çalışıyor. Araç yüzde bildirirse burada gösterilecek.");
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(500));
            });
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.columns(2, |columns| {
                for (column, repair) in columns.iter_mut().zip([false, true]) {
                    p.card().inner_margin(12).show(column, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            bold(if repair { "Onarım" } else { "Denetim" }, 17.).color(if repair {
                                p.warn
                            } else {
                                p.accent
                            }),
                        );
                        for (i, t) in TASKS.iter().enumerate().filter(|(_, t)| t.repair == repair) {
                            if ui
                                .add_sized(
                                    [ui.available_width(), 33.],
                                    Button::selectable(self.selected == i, t.title),
                                )
                                .on_hover_text(t.line())
                                .clicked()
                            {
                                self.selected = i;
                            }
                        }
                    });
                }
            });
        });
        let task = &TASKS[self.selected];
        let explanation = match task.key {
            "check" => "Windows’un daha önce kaydettiği bileşen deposu bozulmalarını kontrol eder.",
            "scan" => {
                "Bileşen deposunu ayrıntılı tarar. Bozulma saptarsa onarım yapmadan raporlar."
            }
            "verify" => "Korunan sistem dosyalarının bütünlüğünü denetler. Dosyaları değiştirmez.",
            "repair-image" => {
                "Bileşen deposundaki bozulmaları onarır. Windows Update üzerinden dosya indirebilir."
            }
            _ => "Korunan sistem dosyalarını tarar ve bozuk dosyaları onarmaya çalışır.",
        };
        p.card().inner_margin(15).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.label(bold(task.title,18.));
            ui.label(explanation);
            ui.colored_label(p.muted,task.line());
            if task.repair{ui.colored_label(p.warn,"Windows dosyaları değişebilir. Yeniden başlatma gerekebilir.");}
            if !admin{ui.colored_label(p.warn,"Bu araçları çalıştırmak için üst çubuktan yönetici olarak açın.");}
            ui.horizontal_wrapped(|ui|{
                ui.add_enabled_ui(admin&&!busy,|ui|{
                    if p.button(ui,if task.repair{"Onarımı incele"}else{"Denetimi incele"},true).clicked(){
                        let mut args=vec!["maintenance".into(),task.key.into()];
                        if task.repair{args.push("--yes".into())}
                        action=Some(Action::Confirm(task.title.into(),args,format!("{}\n{explanation}\nİşlem uzun sürebilir. Tamamlanana kadar bilgisayarı kapatmayın.",task.line())));
                    }
                });
                if ui.link("Sistem sağlığı").clicked(){action=Some(Action::Open(28))}
                if ui.link("Sistem kurtarma").clicked(){action=Some(Action::Open(30))}
            });
        });
        action
    }
    pub fn recovery(&self, ui: &mut Ui, p: Palette, admin: bool, busy: bool) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(bold("Sistem kurtarma", 28.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!busy, Button::new("Yenile")).clicked() {
                    action = Some(Action::Refresh)
                }
            });
        });
        ui.colored_label(
            p.muted,
            "Windows geri yükleme noktaları sistem dosyalarını ve ayarları kapsar.",
        );
        p.card().inner_margin(15).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.label(bold("Windows sistem koruması",18.));
            ui.label("Önemli bir değişiklikten önce yeni bir nokta oluşturun veya mevcut bir noktaya dönmek için Windows sihirbazını açın.");
            if !admin{ui.colored_label(p.warn,"Yeni bir nokta oluşturmak için yönetici izni gerekir.");}
            ui.horizontal_wrapped(|ui|{
                ui.add_enabled_ui(!busy&&admin,|ui|{
                    if p.button(ui,"Korumayı aç",false).clicked(){
                        action=Some(Action::Confirm("Sistem korumasını aç".into(),vec!["recovery".into(),"enable".into(),"--yes".into()],"Windows tüm sürücülerde sistem korumasını başlatacak. Bu işlem disk alanı kullanabilir. Geri yükleme noktası ayrıca oluşturulur.".into()));
                    }
                    if p.button(ui,"Nokta oluştur",true).clicked(){
                        action=Some(Action::Confirm("Nokta oluştur".into(),vec!["recovery".into(),"point".into(),"--yes".into()],"Sistem koruması etkin olmalıdır. Windows disk alanı kullanır ve kısa aralıklarla yeni nokta oluşturmayı sınırlayabilir.".into()));
                    }
                });
                ui.add_enabled_ui(!busy,|ui|{
                    if p.button(ui,"Kurtarma sihirbazını aç",false).clicked(){
                        action=Some(Action::Confirm("Kurtarma sihirbazı".into(),vec!["recovery".into(),"wizard".into(),"--yes".into()],"Windows sihirbazı açılacak. Geri yükleme noktasını ve işlemi ayrıca Windows’ta onaylamanız gerekir.".into()));
                    }
                });
            });
        });
        p.card().inner_margin(15).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold("Geri yükleme noktaları", 18.));
            match &self.points {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    ui.colored_label(p.warn, "Windows geri yükleme noktaları okunamadı.");
                    ui.label(e.trim());
                }
                Some(Ok(rows)) if rows.is_empty() => {
                    ui.label("Kayıtlı geri yükleme noktası bulunamadı.");
                }
                Some(Ok(rows)) => {
                    ScrollArea::vertical()
                        .id_salt("recovery-points")
                        .max_height(250.)
                        .show_rows(ui, 35., rows.len(), |ui, range| {
                            for i in range {
                                let row = &rows[i];
                                ui.horizontal(|ui| {
                                    ui.set_height(35.);
                                    ui.colored_label(p.muted, row.date());
                                    ui.colored_label(p.accent, format!("#{}", row.sequence_number));
                                    let text = row
                                        .description
                                        .as_deref()
                                        .unwrap_or("Açıklama yok")
                                        .replace(['\n', '\r'], " ");
                                    ui.add(Label::new(&text).truncate()).on_hover_text(text);
                                });
                            }
                        });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.link("Ayar yedekleri").clicked() {
                action = Some(Action::Open(23))
            }
            if ui.link("Değişiklikleri geri al").clicked() {
                action = Some(Action::Open(24))
            }
            if ui.link("Windows onarımı").clicked() {
                action = Some(Action::Open(29))
            }
        });
        action
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn access_failure_empty_list_and_points_are_distinct() {
        let mut tools = Tools::default();
        tools.receive(Err("denied".into()));
        assert!(matches!(tools.points, Some(Err(_))));
        tools.receive(Ok("[]".into()));
        assert!(tools.points.unwrap().unwrap().is_empty());
        let mut tools = Tools::default();
        tools.receive(Ok(r#"[{"SequenceNumber":14,"Description":"Örnek","CreationTime":"20261107141200.000000+180"},{"SequenceNumber":12,"CreationTime":null}]"#.into()));
        let rows = tools.points.unwrap().unwrap();
        assert_eq!(rows[0].date(), "07.11.2026  •  14:12");
        assert_eq!(rows[1].date(), "Tarih bilinmiyor");
    }
}
