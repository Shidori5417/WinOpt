pub struct Page {
    pub name: &'static str,
    pub hint: &'static str,
    pub actions: &'static [(&'static str, &'static str)],
}
macro_rules! page {
    ($title:literal,$hint:literal,$($label:literal=>$cmd:literal),+) => {Page{name:$title,hint:$hint,actions:&[$(($label,$cmd)),+]}};
}
macro_rules! catalog{
    ($title:literal,$key:literal)=>{Page{name:$title,hint:"Ayarları seçin ve değişiklikleri önizleyin. Mevcut durumu tarayarak kontrol edebilirsiniz.",actions:&[
        ("Ayarlar",concat!("list --catalog ",$key)),
        ("Durumu tara",concat!("audit --catalog ",$key," --json")),
        ("Önizle",concat!("apply --catalog ",$key," --dry-run --only @")),
        ("Uygula",concat!("apply --catalog ",$key," --only @ --yes")),
        ("Ayrıntılar",concat!("audit --catalog ",$key," --details"))
    ]}};
}
pub const PAGES: &[Page] = &[
    page!("Genel bakış","Bilgisayarınızın donanımını ve Windows sürümünü inceleyin.","Donanım"=>"hardware","Sağlık"=>"health","5 sn ölç"=>"measure"),
    page!("Canlı izleme","Ölçümler ekran açıkken otomatik yenilenir.","Sensör raporu"=>"monitor"),
    catalog!("Gizlilik", "gizlilik"),
    catalog!("Performans", "performans"),
    catalog!("Oyun ayarları", "gaming"),
    catalog!("Güç yönetimi", "guc"),
    catalog!("Kişiselleştirme", "kisisellestirme"),
    catalog!("Ağ ayarları", "ag"),
    page!("DNS testi","Testler ağ üzerinden yapılır. Kaydet seçeneği sonuçları yerel geçmişe ekler.","Ölç"=>"bench","Ölç ve kaydet"=>"bench --save","Geçmiş"=>"bench --history","Bağlantı"=>"bench --quality","JSON aktar"=>"bench --export @","Geçmişi sil"=>"bench --clear-history --yes"),
    page!("Ağ trafiği","Bağdaştırıcı sayaçları ve etkin TCP bağlantıları.","Bağlantılar"=>"traffic","Kaydet"=>"traffic --save @"),
    page!("Uygulamalar","WinGet üzerinden yüklemek veya kaldırmak istediğiniz uygulamaları seçin.","Kurulu olanlar"=>"apps list --installed","Yükle"=>"apps install @ --yes","Kaldır"=>"apps uninstall @ --yes"),
    page!("Güncellemeler","WinGet güncellemelerini veya Windows geçmişini inceleyin.","Uygulamalar"=>"apps upgrade","Windows"=>"updates","Güncelle"=>"apps upgrade @ --yes","Tümünü güncelle"=>"apps upgrade --all --yes"),
    page!("Debloat","Profil adını yazın. Kaldırma işlemi kullanıcı paketlerini siler ve geri alınamaz.","Profiller"=>"debloat --profiles","Paketleri tara"=>"debloat","Seçimi önizle"=>"debloat --only @ --remove --dry-run","Seçimi kaldır"=>"debloat --only @ --remove --yes","Önizle"=>"debloat --profile @ --remove --dry-run","Kaldır"=>"debloat --profile @ --remove --yes","Geçmiş"=>"debloat --history"),
    page!("Başlangıç","Kullanıcı hesabınızdaki düzenlenebilir başlangıç girdilerini seçin.","Düzenlenebilir"=>"startup --editable","Tümünü göster"=>"startup --details","Etkinleştir"=>"startup --enable @ --yes","Devre dışı bırak"=>"startup --disable @ --yes"),
    page!("Servisler","Yalnızca izin verilen isteğe bağlı servisler değiştirilebilir.","Düzenlenebilir"=>"services --editable","Tümü"=>"services --details","Otomatik"=>"services --auto @ --yes","Otomatik (gecikmeli)"=>"services --delayed-auto @ --yes","Elle"=>"services --manual @ --yes","Devre dışı bırak"=>"services --disable @ --yes"),
    page!("Depolama","Büyük ve yinelenen dosyalar için klasör yolunu girin. Taramalar salt okunur.","Tara"=>"storage","Tarayıcıları tara"=>"storage --browsers --details","Geçmiş"=>"storage --history","Büyük dosyalar"=>"storage --large @","Kopyalar"=>"storage --duplicates @","Alan haritası"=>"storage --map @ --json"),
    page!("Disk temizliği","Önizleme için dosya seçin. Kalıcı silme geri alınamaz.","Dosyaları tara"=>"storage --details","Önizle"=>"storage --clean --dry-run","Temizle"=>"storage --clean --yes","Geçmiş"=>"storage --history"),
    page!("Oyun kitaplığı","Steam, Epic Games ve Xbox oyunlarını bulun. GPU tercihi ve oturum profili için bir oyun seçin.","Tara"=>"games","Windows"=>"games --gpu @ 0 --yes","Tasarruf"=>"games --gpu @ 1 --yes","Performans"=>"games --gpu @ 2 --yes","Profiller"=>"games --profiles","Oyun profili"=>"games --save @ gaming --yes","Rekabetçi"=>"games --save @ competitive --yes","Profili kaldır"=>"games --forget @ --yes","İzlemeyi başlat"=>"games --watch @ --yes","Durum"=>"games --status","Durdur"=>"games --stop --yes","Oturumu kurtar"=>"games --recover --yes","Uyumluluk"=>"games --check","Yük ölç"=>"games --load"),
    page!("Kare süreleri","Çalışan bir oyun seçip 30 saniyelik ölçüm başlatın veya PresentMon CSV dosyası açın. İlk canlı ölçümde PresentMon indirilir.","Geçmiş"=>"frames --json --history","CSV incele"=>"frames --json @","Geçmişe aktar"=>"frames --json --import @"),
    page!("Sürücüler","Donanım sürümlerini ve imza durumunu inceleyin.","Listele"=>"drivers","Önceki tarama"=>"drivers --cached","INF yedekle"=>"drivers --export @ --yes","Güncelleme ara"=>"drivers --scan","Yükle"=>"drivers --install @ --yes"),
    page!("Pil ve güç","Etkin güç planını ve varsa pil bilgilerini gösterir.","Yenile"=>"battery"),
    page!("Güvenlik","Defender ve güvenlik duvarı durumunu salt okunur görüntüleyin.","Denetle"=>"security"),
    page!("Profiller","Hazır profil seçin veya altı katalogdan kendi seçiminizi oluşturun. JSON açmak ayarları değiştirmez.","Önizle"=>"profiles preview --only @","Seçimi uygula"=>"profiles apply --only @ --yes","JSON aç"=>"profiles inspect @","Seçimi kaydet"=>"profiles export @"),
    page!("Ayar yedekleri","Kullanıcı ayarlarını yedekleyin ve kayıtlı değerleri karşılaştırın.","Listele"=>"profiles backups","Yedekle"=>"profiles backup","Karşılaştır"=>"profiles diff @","Geri yükle"=>"profiles restore @ --yes"),
    page!("Geri alma","Etkin kayıtları arayın ve geri alınacak değişiklikleri inceleyin.","Kayıtlar"=>"journals","Önizle"=>"revert --dry-run --journal @","Geri al"=>"revert --journal @ --yes"),
    page!("Ayarlar ve sürüm","Görünümü, güncelleme tercihlerini ve winopt komutunu yönetin.","Durum"=>"path","Komutu ekle"=>"path enable --yes","Komutu kaldır"=>"path disable --yes"),
    page!("Sistem analizi","Sistem durumunu inceleyip önerileri değerlendirin.","Analiz et"=>"analysis","Oyun"=>"analysis oyun","Geliştirici"=>"analysis gelistirici","Gizlilik"=>"analysis gizlilik","Donanım"=>"hardware","Ölçüm"=>"measure"),
    page!("Test merkezi","Karşılaştırılabilir sonuçlar için arka plan işlerini kapatın. İnternet testleri veri kullanır.","Referans ölç"=>"lab baseline","Geçmiş"=>"lab history","Oyun yükü"=>"lab game-load","Uyumluluk"=>"lab game-check","CPU 30 sn"=>"lab cpu30","CPU 60 sn"=>"lab cpu60","Açılış"=>"lab boot","Disk"=>"lab disk","Güç"=>"lab power","Sıcaklık"=>"lab thermal","Yerel ağ ve internet"=>"lab quality","IPv4"=>"lab ipv4","IPv6"=>"lab ipv6","Boşta"=>"lab idle","İndirme"=>"lab download","Yükleme"=>"lab upload"),
    page!("Sistem sağlığı","Olay günlüğündeki hataları ve donmaları inceleyin.","Olaylar"=>"health","Kritik"=>"health --filter critical","Sistem"=>"health --filter system","Çökme"=>"health --filter crash","Donma"=>"health --filter hang"),
    page!("Windows onarımı","Önce denetleyin. Onarım yönetici izni gerektirir ve uzun sürebilir.","Hızlı denetle"=>"maintenance check","İmajı tara"=>"maintenance scan","Dosyaları doğrula"=>"maintenance verify","İmajı onar"=>"maintenance repair-image --yes","Dosyaları onar"=>"maintenance repair-files --yes"),
    page!("Sistem kurtarma","Windows geri yükleme noktalarını yönetin.","Listele"=>"recovery points","Nokta oluştur"=>"recovery point --yes","Kurtarma sihirbazı"=>"recovery wizard --yes"),
    page!("Yüklü programlar","Kaldırmak için önce listeden bir program seçin. Kaldırıcı ayrı bir pencere açabilir.","Tara"=>"apps installed","Önizle"=>"apps remove-installed @ --dry-run","Kaldır"=>"apps remove-installed @ --yes"),
    page!("Paket aktarımı","WinGet paket listeleri için JSON dosyası seçin veya yeni bir dosya yolu girin.","Dışa aktar"=>"apps export -o @","İçe aktar"=>"apps import -i @ --yes"),
    page!("Donanım","Windows ve bileşen bilgileri • Seri numaraları ve cihaz kimlikleri sorgulanmaz.","Yenile"=>"hardware --json"),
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
