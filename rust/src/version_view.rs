use crate::{
    theme::*,
    version::{self, Update},
};
use eframe::egui::*;
pub enum Action {
    Check(Vec<String>),
    Confirm {
        args: Vec<String>,
        label: String,
        preview: String,
    },
    Path(&'static str, &'static str),
}
pub struct Versions {
    prior: Option<String>,
    release: Option<Result<Update, String>>,
    path: Option<Result<String, String>>,
}
impl Default for Versions {
    fn default() -> Self {
        Self {
            prior: version::previous(),
            release: None,
            path: None,
        }
    }
}
impl Versions {
    pub fn receive(&mut self, args: &[String], raw: Result<String, String>) {
        if args.first().is_some_and(|s| s == "path") {
            self.path = Some(raw);
            return;
        }
        self.release = Some(raw.and_then(|s| {
            serde_json::from_str(&s).map_err(|_| "Güncelleme yanıtı okunamadı.".into())
        }));
    }
    pub fn check(previous: bool) -> Action {
        let mut args = vec!["apps".into(), "update-check".into(), "--json".into()];
        if previous {
            args.push("--previous".into());
        }
        Action::Check(args)
    }
    fn confirm(info: &Update) -> Action {
        let mut args = vec![
            "apps".into(),
            if info.prepared {
                "update-open"
            } else {
                "update-install"
            }
            .into(),
            "--json".into(),
        ];
        if info.rollback {
            args.push("--previous".into());
        }
        args.extend([
            "--expected".into(),
            info.tag.clone(),
            info.digest.clone(),
            "--yes".into(),
        ]);
        let title = if info.prepared {
            "Yeni pencerede aç"
        } else {
            "Ayrı klasöre indir"
        };
        let label = format!("{title} • Rust {}", info.tag);
        let preview = format!(
            "{}  •  {:.1} MiB\nSHA-256\n{}",
            if info.rollback {
                "Önceki sürüm"
            } else {
                "Kararlı sürüm"
            },
            info.size as f64 / 1048576.,
            info.digest
        );
        Action::Confirm {
            args,
            label,
            preview,
        }
    }
    pub fn draw(&mut self, ui: &mut Ui, p: Palette, busy: bool, admin: bool) -> Option<Action> {
        let mut action = None;
        p.card().show(ui,|ui|{
 ui.set_width(ui.available_width());
 ui.label(bold("Rust sürümleri",18.));
 ui.colored_label(p.muted,"Kararlı paketler ayrı klasöre indirilir. Açmadan önce dosyalar GitHub özetiyle yeniden doğrulanır.");
 let supported=!admin&&cfg!(target_arch="x86_64");
 if !supported{ui.colored_label(p.warn,"İndirmek veya açmak için WinOpt x64’ü normal kullanıcı olarak başlatın.");}
 ui.add_enabled_ui(!busy,|ui|{
 ui.horizontal_wrapped(|ui|{
 if p.button(ui,"Güncellemeleri denetle",true).clicked(){action=Some(Self::check(false));}
 if let Some(tag)=&self.prior && ui.button(format!("Önceki sürüme dön · {tag}")).clicked(){action=Some(Self::check(true));}
 });
 });
 match &self.release{
 Some(Ok(info))=>{
 ui.label(bold(format!("GitHub  ·  v{}",info.tag),16.));
 ui.label(&info.message);
 if info.size>0{
 ui.horizontal_wrapped(|ui|{
 ui.colored_label(p.muted,format!("{:.1} MiB",info.size as f64/1048576.)).on_hover_text(&info.digest);
 if ui.add_enabled(supported&&!busy,Button::new(if info.prepared{"Doğrula ve aç"}else{"Paketi hazırla"})).clicked(){
 action=Some(Self::confirm(info));
 }
 });
 }
 },
 Some(Err(e))=>{ui.colored_label(p.warn,e);},None=>{}
 }
 });
        p.card().show(ui,|ui|{
 ui.set_width(ui.available_width());
 ui.label(bold("Terminal ve Çalıştır",18.));
 ui.colored_label(p.muted,"winopt komutunun hangi klasörü açtığını kontrol edin. Kurulumla eklenen komut ve Başlat kısayolu güncellemeleri izler.");
 ui.horizontal_wrapped(|ui|{
 for (label,cmd) in [("Durumu göster","path"),("Komutu ekle","path enable --yes"),("Komutu kaldır","path disable --yes")]{
 if ui.add_enabled(!busy&&(!admin||cmd=="path"),Button::new(label)).clicked(){action=Some(Action::Path(label,cmd));}
 }
 });
 if let Some(s)=&self.path{match s{Ok(v)=>ui.label(v.trim()),Err(e)=>ui.colored_label(p.warn,e.trim())};}
 });
        if matches!(action, Some(Action::Check(_))) {
            self.release = None;
        }
        action
    }
    #[cfg(feature = "image")]
    pub fn sample(&mut self) {
        self.prior = Some("1.1.0".into());
        self.release = Some(Ok(Update {
            tag: "1.2.0".into(),
            size: 5242880,
            digest: "a".repeat(64),
            rollback: false,
            prepared: true,
            available: true,
            message: "Örnek görünüm • Paket hazır.".into(),
        }));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirm_binds_target_and_open_is_separate() {
        let mut r = Update {
            tag: "1.1.0".into(),
            size: 32,
            digest: "a".repeat(64),
            rollback: true,
            prepared: false,
            available: true,
            message: String::new(),
        };
        for command in ["update-install", "update-open"] {
            let Action::Confirm { args, .. } = Versions::confirm(&r) else {
                panic!()
            };
            assert_eq!(args[1], command);
            assert_eq!(
                &args[3..],
                ["--previous", "--expected", "1.1.0", &r.digest, "--yes"]
            );
            r.prepared = true;
        }
    }
}
