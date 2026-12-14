use crate::{panels, theme::*};
use eframe::egui::*;

pub enum Action {
    Read(Vec<String>),
    Save(Vec<String>),
    Confirm(Vec<String>, String),
}
struct Plan {
    hash: String,
    summary: String,
    count: usize,
    args: Vec<String>,
}
impl Plan {
    fn parse(args: &[String], output: &str) -> Result<Self, String> {
        let mut hash = None;
        let mut lines = Vec::new();
        let mut count = 0;
        for line in output.lines() {
            if let Some(key) = line.strip_prefix("Önizleme özeti • ") {
                if hash.is_some() || key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err("Önizleme özeti geçersiz.".into());
                }
                hash = Some(key.to_owned());
            } else {
                if line.starts_with("KURULACAK • ") {
                    count += 1;
                }
                lines.push(line);
            }
        }
        let args = args
            .strip_suffix(&["--dry-run".into(), "--snapshot".into(), "new".into()])
            .ok_or("Önizleme komutu eşleşmedi.")?
            .to_vec();
        Ok(Self {
            hash: hash.ok_or("Önizleme doğrulanamadı.")?,
            summary: lines.join("\n"),
            count,
            args,
        })
    }
    fn confirm(&self) -> Option<Action> {
        if self.count == 0 {
            return None;
        }
        let mut args = self.args.clone();
        args.extend(["--yes".into(), "--snapshot".into(), self.hash.clone()]);
        Some(Action::Confirm(args, self.summary.clone()))
    }
}
#[derive(Default)]
pub struct Transfer {
    export: bool,
    others: bool,
    scope: usize,
    file: String,
    plan: Option<Plan>,
    message: Option<Result<String, String>>,
}
impl Transfer {
    fn preview(&self) -> Vec<String> {
        let mut args = vec![
            "apps".into(),
            "import".into(),
            "-i".into(),
            self.file.clone(),
        ];
        if self.scope != 0 {
            args.extend([
                "--scope".into(),
                if self.scope == 1 { "user" } else { "machine" }.into(),
            ]);
        }
        args.extend(["--dry-run".into(), "--snapshot".into(), "new".into()]);
        args
    }
    pub fn receive(&mut self, args: &[String], r: Result<String, String>) {
        self.plan = None;
        if args == self.preview() {
            match r.and_then(|s| Plan::parse(args, &s)) {
                Ok(plan) => {
                    self.plan = Some(plan);
                    self.message = None;
                }
                Err(e) => self.message = Some(Err(e)),
            }
        } else {
            self.message = Some(r);
        }
    }
    fn reset(&mut self) {
        self.plan = None;
        self.message = None;
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool) -> Option<Action> {
        let mut action = None;
        ui.label(bold("Paket aktarımı", 28.));
        ui.colored_label(p.muted,"Program listesini başka bir bilgisayara taşıyın. Kişisel dosyalar ve uygulama ayarları aktarılmaz.");
        ui.add_space(8.);
        ui.add_enabled_ui(!busy,|ui|{
            ui.horizontal(|ui|{
                for (export,text) in [(false,"İçe aktar"),(true,"Dışa aktar")]{
                    if ui.selectable_value(&mut self.export,export,text).changed(){self.reset();}
                }
            });
            ui.add_space(6.);
            p.card().inner_margin(18).show(ui,|ui|{
                ui.set_width(ui.available_width());
                if self.export{
                    ui.label(bold("Yüklü programları kaydet",18.));
                    ui.colored_label(p.muted,"WinGet envanterinde bulunan WinOpt katalog uygulamaları JSON dosyasına kaydedilir.");
                    if ui.checkbox(&mut self.others,"Katalog dışındaki desteklenen paketleri de ekle").changed(){self.reset();}
                    ui.add_space(8.);
                    if p.button(ui,"Yeni dosyaya kaydet",true).clicked()&&let Some(path)=panels::save_path("json"){
                        let mut args=vec!["apps".into(),"export".into(),"-o".into(),path];
                        if self.others{args.push("--others".into());}
                        self.reset();action=Some(Action::Save(args));
                    }
                    ui.colored_label(p.muted,"Mevcut dosyaların üzerine yazılmaz.");
                }else{
                    ui.label(bold("Paket listesi",18.));
                    ui.horizontal(|ui|{
                        if p.button(ui,"Dosya seç",false).clicked()&&let Some(path)=panels::pick(false){
                            self.reset();self.file=path;
                        }
                        if self.file.is_empty(){ui.colored_label(p.muted,"WinOpt veya WinGet JSON dosyası");}
                        else{ui.add(Label::new(&self.file).truncate()).on_hover_text(&self.file);}
                    });
                    ui.add_space(6.);
                    ui.separator();
                    ui.label(bold("Kurulum kapsamı",16.));
                    ui.horizontal_wrapped(|ui|{
                        for (i,text) in ["Varsayılan","Bu hesap","Tüm kullanıcılar"].iter().enumerate(){
                            if ui.selectable_value(&mut self.scope,i,*text).changed(){self.reset();}
                        }
                    });
                    ui.colored_label(p.muted,"Kapsam seçimi WinGet paketleri için geçerlidir. Microsoft Store kendi kurulum kurallarını uygular.");
                    ui.add_space(8.);
                    ui.add_enabled_ui(!self.file.is_empty(),|ui|{
                        if p.button(ui,"Listeyi önizle",true).clicked(){self.reset();action=Some(Action::Read(self.preview()));}
                    });
                }
            });
            if let Some(plan)=&self.plan{
                ui.add_space(8.);
                p.card().inner_margin(16).show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui|{
                        ui.label(bold(format!("{} paket kurulacak",plan.count),18.));
                        ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                            if plan.count>0&&p.button(ui,"Onaya geç",true).clicked(){action=plan.confirm();}
                        });
                    });
                    for line in plan.summary.lines(){
                        let color=if line.starts_with("KURULACAK • "){p.accent}else if line.starts_with("ATLANDI • "){p.muted}else{p.fg};
                        ui.colored_label(color,line);
                    }
                });
            }
        });
        if let Some(msg) = &self.message {
            match msg {
                Ok(s) => ui.label(s),
                Err(e) => ui.colored_label(p.warn, e),
            };
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reviewed_file_and_scope_are_approved() {
        let mut view = Transfer {
            file: "Örnek 1.json".into(),
            scope: 2,
            ..Default::default()
        };
        let args = view.preview();
        let key = "a".repeat(64);
        let plan = format!(
            "Önizleme özeti • {key}\nKURULACAK • Example.Test (winget)\nATLANDI • Example.Skip"
        );
        view.receive(&args, Ok(plan.clone()));
        let Some(Action::Confirm(cmd, summary)) = view.plan.as_ref().unwrap().confirm() else {
            panic!()
        };
        assert_eq!(
            cmd,
            [
                "apps",
                "import",
                "-i",
                "Örnek 1.json",
                "--scope",
                "machine",
                "--yes",
                "--snapshot",
                &key
            ]
        );
        assert!(!summary.contains(&key));
        assert!(summary.contains("Example.Test"));
        view.scope = 1;
        view.receive(&args, Ok(plan));
        assert!(view.plan.is_none());
    }
    #[test]
    fn no_action_for_empty_plan_or_invalid_digest() {
        let args = Transfer::default().preview();
        let key = format!("Önizleme özeti • {}", "a".repeat(64));
        assert!(Plan::parse(&args, &key).unwrap().confirm().is_none());
        assert!(Plan::parse(&args, &format!("{key}\n{key}")).is_err());
        assert!(Plan::parse(&args, "Önizleme özeti • abc").is_err());
    }
}
