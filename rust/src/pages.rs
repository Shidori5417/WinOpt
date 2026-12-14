pub struct Page {
    pub name: &'static str,
    pub hint: &'static str,
    pub actions: &'static [(&'static str, &'static str)],
}
macro_rules! page {
    ($title:literal,$hint:literal,$($label:literal=>$cmd:literal),+) => {Page{name:$title,hint:$hint,actions:&[$(($label,$cmd)),+]}};
}
macro_rules! catalog{
    ($title:literal,$key:literal)=>{Page{name:$title,hint:"Uygulamak için listeden bir veya daha fazla ayar kimliği girin. Virgülle ayırın.",actions:&[
        ("Ayarlar",concat!("list --catalog ",$key)),
        ("Durumu tara",concat!("audit --catalog ",$key," --details")),
        ("Önizle",concat!("apply --catalog ",$key," --dry-run --only @")),
        ("Uygula",concat!("apply --catalog ",$key," --only @ --yes"))
    ]}};
}
pub const PAGES: &[Page] = &[
    page!("Genel bakış","Bilgisayarınızın donanımını ve Windows sürümünü inceleyin.","Donanım"=>"hardware","Sağlık"=>"health","5 sn ölç"=>"measure"),
    page!("Canlı izleme","Ölçümler ekran açıkken otomatik yenilenir.","Başlat"=>"monitor","Duraklat"=>"stop"),
    catalog!("Gizlilik", "gizlilik"),
    catalog!("Performans", "performans"),
    catalog!("Oyun ayarları", "gaming"),
    catalog!("Güç yönetimi", "guc"),
    catalog!("Kişiselleştirme", "kisisellestirme"),
    catalog!("Ağ ayarları", "ag"),
    page!("DNS testi","Testler ağ üzerinden yapılır. Kaydet seçeneği sonuçları yerel geçmişe ekler.","DNS ve ping"=>"bench","Ölç ve kaydet"=>"bench --save","Geçmiş"=>"bench --history","Bağlantı"=>"bench --quality"),
    page!("Ağ trafiği","Bağdaştırıcı sayaçları ve etkin TCP bağlantıları.","Yenile"=>"traffic"),
    page!("Uygulamalar","Katalogdaki tek bir uygulama kimliğini girin.","Katalog"=>"apps list --no-status","Paketler"=>"apps presets","Yükle"=>"apps install @ --yes","Kaldır"=>"apps uninstall @ --yes"),
    page!("Güncellemeler","WinGet güncellemelerini veya Windows geçmişini inceleyin.","Uygulamalar"=>"apps upgrade","Windows"=>"updates","Güncelle"=>"apps upgrade @ --yes"),
    page!("Debloat","Profil adını yazın. Kaldırma işlemi kullanıcı paketlerini siler ve geri alınamaz.","Profiller"=>"debloat --profiles","Önizle"=>"debloat --profile @ --remove --dry-run","Kaldır"=>"debloat --profile @ --remove --yes","Geçmiş"=>"debloat --history"),
    page!("Başlangıç","Kendi hesabınızdaki başlangıç girdisinin adını girin.","Listele"=>"startup --details","Etkinleştir"=>"startup --enable @ --yes","Devre dışı bırak"=>"startup --disable @ --yes"),
    page!("Servisler","İzin verilen isteğe bağlı servislerden birinin adını girin.","Listele"=>"services","Otomatik"=>"services --auto @ --yes","Elle"=>"services --manual @ --yes","Devre dışı bırak"=>"services --disable @ --yes"),
    page!("Depolama","Büyük ve yinelenen dosyalar için klasör yolunu girin. Taramalar salt okunur.","Tara"=>"storage","Geçmiş"=>"storage --history","Büyük dosyalar"=>"storage --large @","Kopyalar"=>"storage --duplicates @"),
    page!("Disk temizliği","14 günden eski geçici dosyalar kalıcı olarak silinir. Önce önizleyin.","Önizle"=>"storage --clean --dry-run","Temizle"=>"storage --clean --yes","Geçmiş"=>"storage --history"),
    page!("Oyun kitaplığı","GPU seçimi için oyunun .exe dosyasının tam yolunu girin.","Tara"=>"games","Windows"=>"games --gpu @ 0 --yes","Tasarruf"=>"games --gpu @ 1 --yes","Performans"=>"games --gpu @ 2 --yes"),
    page!("Kare süreleri","PresentMon CSV dosyasının yolunu girin.","Analiz et"=>"frames @","Geçmiş"=>"frames --history"),
    page!("Sürücüler","Donanım sürümlerini ve imza durumunu inceleyin.","Listele"=>"drivers"),
    page!("Pil ve güç","Etkin güç planını ve varsa pil bilgilerini gösterir.","Yenile"=>"battery"),
    page!("Güvenlik","Defender ve güvenlik duvarı durumunu salt okunur görüntüleyin.","Denetle"=>"security"),
    page!("Profiller","Profil adını yazın ve uygulamadan önce değişiklikleri inceleyin.","Listele"=>"profiles list","Öneri"=>"profiles recommend","Önizle"=>"profiles preview @","Uygula"=>"profiles apply @ --yes"),
    page!("Ayar yedekleri","Karşılaştırmak veya geri yüklemek için yedeğin tam yolunu girin.","Listele"=>"profiles backups","Yedekle"=>"profiles backup","Karşılaştır"=>"profiles diff @","Geri yükle"=>"profiles restore @ --yes"),
    page!("Geri alma","Listelenen JSON kaydının tam yolunu girin. Önce değişiklikleri inceleyin.","Kayıtlar"=>"journals","Önizle"=>"revert --dry-run --journal @","Geri al"=>"revert --journal @ --yes"),
    page!("Sürüm ve komut","Bu klasörü kullanıcı PATH’ine ekleyerek Win + R veya terminalden winopt yazabilirsiniz.","Durum"=>"path","Komutu ekle"=>"path enable --yes","Komutu kaldır"=>"path disable --yes"),
];

pub fn arguments(template: &str, value: &str) -> Result<Vec<String>, String> {
    let v = value.trim().trim_matches('"');
    if template.split_whitespace().any(|x| x == "@")
        && (v.is_empty() || v.starts_with('-') || v.contains(['\n', '\r', '\0']))
    {
        return Err("Önce geçerli bir kimlik veya yol girin.".into());
    }
    Ok(template
        .split_whitespace()
        .map(|s| if s == "@" { v } else { s }.to_owned())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_input_required() {
        for page in PAGES {
            for (_, template) in page.actions {
                if template.contains("--yes") && template.contains('@') {
                    assert!(arguments(template, "").is_err());
                    assert!(arguments(template, "--all").is_err());
                }
            }
        }
        assert_eq!(
            arguments("storage --large @", r"C:\Bir klasör")
                .unwrap()
                .len(),
            3
        );
    }
}
