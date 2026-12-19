# WinOpt • Rust geliştirme sürümü

[Arayüz önerileri ve kabul ölçütleri](ARAYUZ.md)

Yönetici izni gereken ve gerekmeyen ayarları birlikte seçtiğinizde **Diğerlerini önizle** ile yalnızca mevcut oturumda uygulanabilecek değişiklikleri inceleyebilirsiniz. **Yönetici olarak aç** seçeneği yalnızca açık kataloğun seçimlerini ve varsa seçilen oyun yolunu taşır. Yeni pencere ayarları tekrar tarar ve uygulamadan önce yeniden onay ister. Güç planını diğer ayarlardan ayrı uygulayın.

ZIP dosyasını bir klasöre çıkarın ve **winopt.exe** dosyasını açın. Yanındaki **winopt-cli.exe**, kataloglar ve lisans klasörü aynı yerde kalmalı. Rust arayüzü ve komut motoru C# uygulaması, .NET 10 veya PowerShell başlatmadan çalışır. Bazı işlemler Windows'un yerleşik araçlarını kullanır. Uygulama kurulumu için WinGet gerekir.

**Ctrl + K** ile ekran adı, işlem, ayar başlığı veya ayar kimliği arayın. Örneğin `telemetry.tasks.off` yazıp Enter tuşuna basarak Gizlilik ekranındaki ilgili ayarı açabilirsiniz. Arama yalnızca listeyi filtreler. Önceki seçimlerinizi korur ve ayarı uygulamaz. Yıldız düğmesi açık ekranı favorilere ekler.

**Ayarlar ve sürüm** ekranında Sistem, Açık veya Koyu temayı seçin. Rust ayarları henüz yoksa eski sürümün `theme.txt` dosyasındaki tercih okunur. Tema, son kullanılan ekranlar, düşük güç modu ve isteğe bağlı güncelleme tercihleri ayrı bir dosyada, `%LOCALAPPDATA%\WinOpt\Rust\ui.json` altında saklanır.

## Windows x64 üzerinde derleme

İsteğe bağlı karşılaştırma için derlenmiş C# sürümü varsa depo kökünden `./rust/tests/Verify-Catalogs.ps1 -Cli ./rust/target/release/winopt-cli.exe -LegacyDll ./src/WinOpt.Cli/bin/Release/net10.0-windows10.0.19041.0/winopt.dll` çalıştırın. Bu test iki motorun ayar listelerini, kaldırma profillerini ve uygulama kimliklerini kategori ve hazır paket bazında karşılaştırır. Sistem ayarlarını değiştirmez.

Kaynak koddan derlemek için `rust/` ve `catalogs/` klasörleri yeterlidir. Paketleme için `scripts/Publish-Rust.ps1` dosyasını da alın. C# kaynakları, çözüm dosyası ve .NET SDK gerekmez.

Kararlı Rust ve Windows derleme araçlarını kullanın. MSVC hedefi için Visual Studio C++ araçları ve Windows SDK, GNU hedefi için MinGW-w64 binutils (`as.exe`, `dlltool.exe` ve `windres.exe`) PATH üzerinde bulunmalıdır. Depo kökünde çalıştırın.

```powershell
cargo build --manifest-path rust/Cargo.toml --locked --bins
cargo test --manifest-path rust/Cargo.toml --locked
cargo clippy --manifest-path rust/Cargo.toml --locked --all-targets -- -D warnings
.\scripts\Publish-Rust.ps1
```

Paketleme betiği iki programı, katalogları, simgeyi, komut dosyasını ve PawnIO modülünün lisansı ile kaynak kodunu yeni bir klasöre yazar. ZIP ve SHA-256 dosyaları `artifacts` altında oluşturulur. Yerel başlatıcı önce Release, ardından Debug derlemesini seçer.

MinGW uzun bir dosya yolu nedeniyle `dlltool` hatası verirse `.\scripts\Publish-Rust.ps1 -TargetDir C:\WinOptBuild` komutuyla yazabildiğiniz kısa bir derleme yolu seçin. Bu seçenek yalnızca Cargo çıktılarını taşır. Uygulamayı `artifacts` içindeki yeni `WinOpt` klasöründen açın.

Windows dosya özelliklerinde iki uygulamanın da ürün adı **WinOpt Rust** olarak görünür. Dosya açıklamaları **WinOpt Desktop** ve **WinOpt CLI** şeklindedir. Sürüm numarası `Cargo.toml` dosyasından alınır. Kataloglar taşınabilir pakette programın yanındaki `catalogs` klasöründen okunur. Geliştirme sırasında `rust\target\debug` ve `rust\target\release` altındaki programlar depo kökündeki katalogları da bulur.

## Genel bakış

Altı katalog ve WinGet ayrı arka plan işlemlerinde taranır. Her kart eşleşen grup sayısını uygulanabilir grup sayısına göre gösterir. Örneğin açık ve koyu tema tek gruptur. Kartı seçerek ilgili ayarları inceleyebilirsiniz. Kurulu uygulama sayısı yalnızca katalogla eşleşen paketleri, güncelleme sayısı ise WinGet'in bildirdiği desteklenen paketleri kapsar. Okunamayan sayılar çizgiyle gösterilir. Arka plan taraması sözleşme kabul etmez. Yönetici oturumunda WinGet özeti otomatik çalıştırılmaz.

**Durdur** arka plan taramasını keser. **Yenile** iki taramayı yeniden başlatır. Sayfadan ayrılınca devam eden taramalar iptal edilir. Geri dönüldüğünde beş dakikadan eski sonuçlar yenilenir. Değişiklik işlemlerinden sonra önbellek temizlenir. Komut satırındaki karşılıkları `overview --json` ve `overview --apps --json` komutlarıdır.

## İlk kullanım

Aşağıdaki komutları ZIP’i çıkardığınız klasörde veya kaynak kodunu derlediyseniz `rust` klasöründe çalıştırın. Depo kökündeki `winopt.cmd` C# sürümüne aittir.

```powershell
.\winopt.cmd
.\winopt.cmd help
.\winopt.cmd validate
.\winopt.cmd list --catalog gaming
.\winopt.cmd apply --only gaming.mode.on --dry-run
.\winopt.cmd journals
.\winopt.cmd revert --journal "C:\ProgramData\WinOpt\journals\örnek.json" --dry-run
```

Eski komut dosyalarındaki seçenek sırası da desteklenir. Örneğin `winopt --only theme.light --dry-run apply` yalnızca önizleme yapar. Debloat taramasında birden çok `--only` filtresi birleştirilir.

Terminalde WinGet kuyruğunu durdurmak için **Ctrl+C** kullanın. WinOpt kalan paketleri başlatmaz ve tamamlanan paketleri yeniden denetler. Devam eden kurulumun sonucu WinGet’e bağlıdır. İkinci Ctrl+C işlemi hemen sonlandırabilir. Arayüzde **Durdur** seçeneği mevcut paketin bitmesini bekler.

Bir ayar kataloğu açıldığında WinOpt her kartın durumunu arka planda denetler. **Eksikler** yalnızca uygulanmamış ve kısmen uygulanmış ayarları gösterir. **Varsayılanları seç** arama filtresinden bağımsız olarak tüm katalogdaki eksik varsayılanları seçer. Desteklenmeyen ve okunamayan kartlar seçime kapalıdır. **Durumu tara** kartları yeniler. **Ayrıntılar** adım düzeyindeki mevcut değerleri gösterir.

Kart verilerini komut satırında almak için `winopt audit --catalog gaming --json` kullanın. Her ayar için toplam ve uygulanmış adım sayıları, eksik adımların yönetici izni gerektirip gerektirmediği ve varsa okuma hatası döner. Genel bakıştaki grup sayısından farklı olarak her seçenek ayrı sayılır.

**Önizle** ile değişecek değerleri inceleyin. **Uygula** seçeneği onay ister. Yalnızca güvendiğiniz katalog ve geri alma kayıtlarını kullanın. Disk temizliği ile paket kaldırma işlemleri geri alma günlüğüne dahil değildir. Dosyalar önizleme sonrasında değişirse arayüz temizliği durdurur.

## Kapsam

**Güncellemeler → WinGet geçmişi** ekranında paket adı veya kimliğiyle arama yapabilirsiniz. **Dikkat gerektirenler** filtresi başarısız, doğrulanamayan, iptal edilen ve ek işlem gerektiren sonuçları gösterir. İşlem sonrasında kurulu paketler okunamazsa sonuç doğrulanamadı olarak kaydedilir.

`winopt apps history --json` kullanıcı ve sistem günlüklerinin her birinden son 2 MiB veriyi okur, aynı işleme ait doğrulama kayıtlarını birleştirir ve en yeni 250 sonucu gösterir. `limited` alanı bu sınırların devreye girdiğini, `skipped` okunamayan satır sayısını belirtir. Tüm kayıtları ayrı satırlar halinde görmek için `winopt apps history` kullanın.

| Alan | Rust sürümündeki durum |
| --- | --- |
| Arayüz | WinOpt UI (Direct3D 11) ile 34 Türkçe ekran, egui yerleşimleri, F12 ile hızlı görünüm, sistem teması, açık ve koyu tema, arama, favoriler, sürükleyip bırakma, arka planda çalışan komutlar |
| Ayarlar | Altı JSON kataloğu, denetim, önizleme, uygulama, geri alma, kullanıcı ayarı yedekleri ve sekiz profil |
| Sistem | Canlı CPU, RAM ve GPU grafikleri, olay filtreleme, sistem analizi, test merkezi, pil, güvenlik, sürücü yedeği ve güncellemeleri, Windows onarımı ve kurtarma |
| Yönetim | Toplu başlangıç ve servis tercihleri, WinGet paketleri, yüklü programlar, kaldırma önizlemesi, Debloat kataloğu, düzenlenebilir profiller ve geçmiş |
| Depolama | Klasör boyutları, büyük ve yinelenen dosyalar, CSV aktarımı, dosya seçimi, temizlik önerileri, tarayıcı önbellekleri ve geçmiş |
| Ağ ve oyun | Ağ trafiği grafikleri, DNS geçmişi, bağlantı kalitesi, oyun keşfi, GPU tercihleri, oturum profilleri, PresentMon kaydı, CSV analizi ve karşılaştırma |
| Kayıtlar | 1.0.3 biçimindeki etkin JSON kayıtları ve tamamlanmış girdiler ayrı tutulur. Geri alma öncesinde mevcut değer tekrar denetlenir. |

## Rust arayüzünde kullanım

**Ağ ayarları** ekranında Ethernet güç tasarrufu veya kesme yumuşatma değişirse önizleme etkilenen kartları gösterir. Onaydan sonra WinOpt, doğrulanan değişikliklerin ait olduğu her fiziksel kartı bir kez yeniden başlatmayı dener. Geri almada da aynı kural geçerlidir. Bu sırada internet, VPN veya uzak masaüstü bağlantısı kesilebilir. Kimliği belirsiz, sanal, gizli ya da devre dışı kartlar yeniden başlatılmaz. Etkinleşme doğrulanamazsa bilgisayarı yeniden başlatmanız önerilir.

Yalnızca DNS sunucularını değiştirmek kartı yeniden başlatmaz. Salt okunur önizleme için `winopt apply --catalog ag --only nic.powersaving.off,nic.interruptmoderation.off --dry-run` kullanın.

**DNS testi** 1–10 tur çalışır. Ping ölçümünü ve geçmişe kaydetmeyi ayrı ayrı kapatabilirsiniz. Yanıt süreleri milisaniye cinsindendir. **İlk tur** ilk turun medyanını, **P90** yanıtların yüzde 90’ının altında kaldığı süreyi gösterir. Üç denemede hiç yanıt alınmayan sunucu atlanır. **Ağ ayarlarında seç** yalnızca ilgili sağlayıcıyı işaretler. Uygulama için ayrıca onay gerekir.

WinOpt aynı alan adını en fazla sekiz sunucuda eşzamanlı ölçer. Her sunucunun ayrı zamanlayıcısı ve iki saniyelik yanıt süresi vardır. VPN veya aracı DNS yanıtı algılandığında hız önerisi gösterilmez. Diğer durumlarda yeşil işaret, hata oranı yüzde 10'un altında olan en hızlı sunucuyu gösterir.

Geçmişteki son 20 ölçümden birini seçtiğinizde, koşullar uygunsa bir önceki kayda göre medyan farkını görürsünüz. Özel DNS adresleri, VPN bağdaştırıcı adları ve ping hedefleri geçmişe yazılmaz. `bench --history --json` kayıtları okur. `bench --rounds 1 --json` canlı sonucu üretir ve `--save` eklenmedikçe kaydetmez. Canlı çıktı IP adreslerini ve algılanan VPN bağdaştırıcı adlarını içerir.

**Test merkezi** dört grupta 16 ölçüm sunar. Karşılaştırma bölümünde aynı yükle önce ve sonra birer ölçüm alın. Her ölçüm yaklaşık 15 saniye sürer. Son 20 kayıt aynı hesaptaki `WinOpt/measurements.json` dosyasında tutulur. Son kaydı daha eski bir kayıtla karşılaştırmak için ilgili satırı seçin. Bellek kapasitesi değişirse karşılaştırma yapılmaz. `lab history --json` geçmişi okur, `lab baseline --json` yeni ölçümü ekler.

**Ağ** grubunda `lab quality` yerel ağ geçidini ve interneti birlikte ölçer. IPv4 ve IPv6 raporları yerel IP ve DNS adreslerini içerir. Raporu paylaşırken bu bilgileri kontrol edin. Gecikmeyi yük altında karşılaştırmak için önce **Boşta** ölçümünü tamamlayın. Aynı bağlantıda 10 dakika içinde bir aktarım başlatıp ilgili testi çalıştırın. Önceki Rust deneme sürümlerinde alınan boşta ölçümleri tek tek yanıt sürelerini içermiyorsa yeniden ölçüm gerekir.

**Depolama** ekranında bir klasörü sürükleyip bırakabilirsiniz. Boyut sınırı büyük dosyalar, kopyalar ve alan haritası için geçerlidir. Varsayılan seçim tüm boyutları içerir. Örneğin `storage --duplicates KLASÖR --min-mib 100 --json` 100 MiB altındaki dosyaları içerik karşılaştırmasından önce eler.

**Disk temizliği** açıldığında 14 günden eski dosyaları tarar. Yaş sınırı 7, 14 veya 30 gün olabilir. Kategori ya da arama değiştiğinde seçim sıfırlanır. Öneriler geçici klasöründeki 30 günden eski, en az 1 MiB boyutundaki en büyük 100 `.tmp` dosyasını kapsar. Önizleme seçilen dosyaların sayısını, boyutunu ve ilk 100 yolu gösterir. Kalıcı silme için ayrıca onay gerekir.

Tarayıcı taraması isteğe bağlıdır. Chrome, Edge, Brave, Firefox ve Zen için yalnızca tanımlı önbellek dizinleri ve dosya adları kabul edilir. Çalışan tarayıcıların dosyaları atlanır. `storage --json --browsers` salt okunur rapor üretir. Tarayıcı temizliği için `--only` ve önizleme özeti zorunludur. Tarayıcılar hariç eski komut satırı grup temizliği davranışı korunur.

**Başlangıç** ve **Servisler** ekranlarında grup, durum ve düzenleme iznine göre filtreleyebilirsiniz. Filtre değişince seçim temizlenir. Filtredekileri seç düğmesi tüm sayfalardaki düzenlenebilir satırları işaretler. Hedef durumdaki kayıtlar atlanır. Servis başlangıç türü değiştirilirken çalışan servis durdurulmaz. `startup --json` ve `services --json` aynı envanteri döndürür. Önizleme ve onay arasında kayıt ya da hedef değişirse yeniden tarama gerekir.

**Uygulamalar** ekranında hazır paketler mevcut seçime eklenir. Filtre dışında kalan seçimler sayılır. Kurulu paketler yükleme sırasında, kurulu olmayanlar kaldırma sırasında atlanır. Çakışan seçimler önizlemeyi engeller. WinGet taraması başarısızsa katalog incelenebilir ve işlemler için yenileme gerekir. **Kuyruğu durdur** çalışan paketin bitmesini bekler ve sıradakileri başlatmaz. `apps list --json` doğrulanmış kataloğu, hazır paketleri, kurulu sürümleri ve varsa tarama hatasını döndürür.

**Güncellemeler** açıldığında WinGet listesini okur ve sonucu bellekte tutar. **Yenile** güncel listeyi getirir. Arama, kapsam değişikliği ve yenileme önceki seçimi temizler. **Görünenleri seç** yalnızca filtrede kalan paketleri işaretler. Sürümü bilinmeyenleri dahil etmek isteğe bağlıdır. **Kuyruğu durdur** başlamış paketi kesmeden sonraki paketleri durdurur. WinGet ve Windows geçmişleri ayrı sekmelerde okunur. Komut satırında `apps upgrade --json` paket adlarını, kimliklerini, kaynaklarını ve sürümlerini listeler.

**Paket aktarımı** WinOpt ve WinGet JSON dosyalarını önizler. Önizlemede kurulu paketler ayrılır. Kurulumdan önce WinOpt dosya içeriğini, kapsamı, paket kaynaklarını ve ilgili yüklü sürümleri yeniden denetler. Bir fark varsa yeni önizleme ister. Dışa aktarım, program listesini yeni bir dosyaya kaydeder. Uygulama verilerini veya belirli sürümleri yedeklemez. Komut satırında `apps import -i liste.json --dry-run --snapshot new` ile alınan özet `apps import -i liste.json --yes --snapshot ÖZET` ile kullanılabilir.

**Yüklü programlar** açıldığında Win32, MSI ve Store kayıtlarını listeler. Program adı, yayıncı veya paket anahtarı ile arayın. Boyuta göre sıralama ve filtreleme diski tekrar taramaz. Kayıt değişirse seçimi yenileyin. **Kaldırmayı incele** önce salt okunur bir önizleme çalıştırır. Onay sonrasında paket kimliği, sürümü, kapsamı ve kaldırma izni yeniden kontrol edilir. Kaldırma geri alınamaz. Komut satırından yapılandırılmış liste için `apps installed --json` kullanın.

**Güvenlik** açıldığında Defender, imza güncellemesi, gerçek zamanlı koruma, Güvenli Önyükleme, TPM sürümü, ağ türleri ve güvenlik duvarı profillerini okur. `security --json` aynı satırları döndürür. TPM sürümü Windows TBS üzerinden sorgulanır. Ayrıntılar için WMI okuması yapılamasa bile algılanan sürüm gösterilir. Bilinmeyen durumlar kapalı sayılmaz. Üçüncü taraf antivirüsleri değerlendirilmez.

**Sistem sağlığı** açıldığında Windows olaylarını arka planda okur. Son 24 saat, 7 gün veya 30 gün arasından seçim yapabilirsiniz. Olay türünü değiştirmek, aramak ve sekiz kayıtlık sayfalarda gezinmek yeni bir tarama başlatmaz. Sistem filtresi kritik olayları da kapsar. Üstteki sayaçlar ve kararlılık tahmini dönemin tamamını, tekrarlanan olaylar listesi ise filtrelenmiş kayıtları gösterir. Eksik günlüklerde puan verilmez.

Komut satırında aynı veriyi almak için `winopt-cli.exe health --json --days 7` çalıştırın. Çıktı uygulama adlarını, olay kaynaklarını, tarihleri ve bilgisayar bilgilerini içerebilir.

- **Sistem analizi** ekranında kullanım amacını seçip **Analiz et** düğmesine basın. Otomatik öneri bellek kapasitesini, kullanımını ve pili dikkate alır. Başlangıç kayıtları ve kısa süreç ölçümü bilgi amaçlıdır. Yalnızca düşük veya orta riskli, mevcut yetkiyle uygulanabilen eksik ayarlar önerilir. Başlangıçta hiçbiri seçilmez. Önizlemeden sonra hedef veya değer değişirse işlem durur. `analysis auto --json` aynı taramayı çalıştırır. Diğer seçenekler `oyun`, `gelistirici` ve `gizlilik`.
- **Profiller** ekranında hazır bir seçimle başlayın veya altı katalogdaki 106 ayardan kendi listenizi oluşturun. JSON açmak ayarları uygulamaz. Kayıt düğmesi ekrandaki seçimi dışa aktarır.
- **Ayar ekranlarında** ilk ölçümü kaydedin ve benzer iş yükünde tekrar ölçün. CPU farkı yüzde puanı, bellek farkı MiB olarak görünür. Ölçümler yalnızca o ekranın açık uygulama oturumunda saklanır.
- **Ağ trafiği** Windows bağdaştırıcı sayaçlarını arka planda okur. İndirme ve yükleme grafikleri aynı ölçeği kullanır. Bağdaştırıcı değişirse önceki hızlar ve toplamlar sıfırlanır. Duraklatılan süre toplama dahil edilmez. **Bağdaştırıcı bilgileri** bölümünde IP, ağ geçidi ve DNS adresleri görünür. **JSON kaydet** ekrandaki yapılandırmayı seçtiğiniz yeni dosyaya yazar. Duraklatıldığında son görüntülenen veriler kullanılır. Dosya ağınıza özel adresler içerir. Komut satırındaki `traffic --save` güncel yapılandırmayı kullanıcı klasörüne kaydeder.
- **Servisler** ekranında ad, durum, başlangıç türü veya bağımlılık arayın. Düzenlenebilir hizmetlerde **Otomatik**, **Otomatik (gecikmeli)**, **Elle** veya **Devre dışı** seçeneklerinden birini seçip önizleyin. Hedef türdeki kayıtlar değişiklik listesinden çıkarılır. Örneğin `winopt services --delayed-auto Spooler --dry-run` yazdırma hizmetinin gecikmeli başlangıç önizlemesini gösterir. Bu seçenek başlangıç uygulamalarına uygulanmaz.
- **Donanım** açıldığında Windows, işlemci, ekran kartı, bellek, anakart, BIOS, disk ve ağ kartı bilgilerini okur. **Özeti kopyala** yalnızca okunabilen satırları panoya gönderir. Yenileme başarısız olduğunda önceki sonuç ve tarama saati korunur. `hardware --json` her satır için kategori, değerler ve okuma durumunu döndürür.
- **Oyun ayarları** ekranına yerel bir `.exe` dosyası bırakın veya **Oyun seç** düğmesini kullanın. Windows seçsin, Güç tasarrufu ve Yüksek performans seçeneklerinden birini diğer oyun ayarlarıyla birlikte önizleyebilirsiniz. Dosyayı değiştirmek önceki GPU seçimini temizler. Oyuna özel seçim genel profillere aktarılmaz. Dosyanın tam yolunu görmek için adının üzerinde bekleyin.
- `winopt audit --catalog gaming --game-exe "C:\Oyunlar\Oyun.exe" --json` dört genel ayarı ve üç GPU tercihini denetler. `winopt apply --catalog gaming --game-exe "C:\Oyunlar\Oyun.exe" --only gaming.mode.on,gaming.gpu.2 --dry-run --snapshot new` birleşik önizleme üretir. Önizleme özeti seçilen yolu, dosya boyutunu, oluşturma ve son yazma zamanlarını ve mevcut grafik tercihini kapsar. Dosya içeriği taranmaz, oyun başlatılmaz.
- **Oyun kitaplığı** Steam, Epic Games ve Xbox oyunlarını kayıtlı profillerle birleştirir. Oyun, mağaza veya dosya arayabilir, `.exe` seçebilir ve GPU tercihini önizleyebilirsiniz. Profil kaydetmek izlemeyi başlatmaz. `games --json` aynı listeyi ve varsa profil okuma hatasını döndürür.
- **Kare süreleri → Tek oturumluk oyun profili** bölümünde Oyun veya Rekabetçi oyun seçip **Oyun seç ve izle** ile yürütülebilir dosyayı belirtin. Önizlemeyi onayladıktan sonra oyunu kendiniz açın. WinOpt kayıtlı profili değiştirmeden ilk eşleşen oturumu izler. Oyun kapanınca veya **İzlemeyi durdur** seçilince değişiklikleri geri almayı dener. **Durum** son sonucu gösterir. Komut satırı karşılıkları `games --watch-once EXE gaming --yes`, `games --watch-once EXE competitive --yes`, `games --status` ve `games --stop --yes`.
- **Kare süreleri** ekranında açık pencerelerden oyunu seçip **30 sn ölç** düğmesine basın. İlk canlı ölçümde PresentMon indirilir ve SHA-256 ile doğrulanır. Oyun yeniden başladıysa listeyi yenileyip tekrar seçin. İşlem numarası aynı kalsa da başlangıç zamanı değişen hedef ölçülmez. Komut satırında `frames --json --processes` ile alınan `pid` ve `started` değerlerini `frames --capture PID --started FILETIME --yes` komutuna verin. Başlangıç zamanı Windows FILETIME değeridir ve tam sayı olarak korunmalıdır.
- CSV inceleme ve geçmişten karşılaştırma için oyun seçmeniz gerekmez. Aynı oyuna ait bir referans seçerek FPS, %1 düşük FPS ve P99 değerlerini karşılaştırın. Grafikte her bölüm en uzun kareyi gösterir.
- **Depolama** ekranında klasör seçip alan haritasını açın. Klasör kutusuna tıklayarak içeriğine inin. Harita dosya boyutlarını gösterir, dosya silmez.
- **Büyük dosyalar** ad ve kategori filtrelerini, beş sıralama seçeneğini ve 200 kayıtlık sayfaları destekler. **Kopyalar** aynı boyuttaki dosyaları SHA-256 ile karşılaştırır. Yolda arama bütün grubu getirir. Korunacak kopyayı seçip TXT inceleme listesi hazırlayabilir veya filtrelenmiş grupları CSV olarak kaydedebilirsiniz. Bu işlemler dosya silmez. Komut satırında `storage --large KLASÖR --json` ve `storage --duplicates KLASÖR --json` aynı tarama verilerini döndürür.

## Bilinen farklar ve açık kontroller

- Canlı izleme sensörleri aynı Rust işlemi içinde arka planda okunur. Donanım, pil, sürücüler, güvenlik, yüklü güncellemeler ve disk raporları doğrudan Windows API'lerini veya WMI'ı kullanır. Güç ve TRIM sorguları Windows'un `powercfg.exe` ve `fsutil.exe` araçlarını çağırır. Erişim izni olmayan bölümler ayrı bildirilir.
- Canlı izlemede CPU ve RAM yaklaşık 1 saniyede, GPU ve sıcaklıklar 2 saniyede güncellenir. Düşük güç modunda aralıklar 3 ve 6 saniyedir. Son 60 örneğin geçerli sıcaklıkları için en düşük ve en yüksek değerler gösterilir. Duraklatma veya simge durumuna küçültme sonrası ilk CPU ölçümü yeni bir başlangıç değeri alır. Önceki oturumdan geciken yanıtlar yok sayılır.
- `monitor` ve `sensor-data` komutları GPU yükü için en fazla 3 saniye bekler. Yük sayacı gecikirse sıcaklıklar yine raporlanabilir. PawnIO erişimi reddedilirse neden gösterilir. WinOpt bu işlem için kendi kendine yetki yükseltmez.
- Başlangıç ekranı kullanıcı ve makine Run anahtarlarını, 32 bit makine kayıtlarını ve iki başlangıç klasörünü tarar. Makine kayıtları ve birden çok kullanıcı girdisiyle eşleşen adlar yalnızca görüntülenir.
- Debloat ve yüklü uygulama ekranları geçerli kullanıcının Appx paketlerini WinRT üzerinden okur. Kaldırma öncesinde paket ailesi, tam ad, sürüm ve kaldırma izni yeniden denetlenir. Windows'un kaldırma engeli listesine erişilemiyorsa kaldırma kapalı kalır. Bu sorguda kullanılan `appxalluserstore.dll` işlevi Windows sürümüne bağlıdır.
- Debloat ekranı `debloat --json` ile kurulu katalog paketlerini, `debloat --history --json` ile mevcut geçmişi okur. Hazır profil yalnızca seçim hazırlar. Filtre dışında kalan seçimler sayılır ve önizlemeye dahil edilir. Kuyruğu durdurmak çalışan paketin tamamlanmasını bekler.
- Komut satırında `debloat --profile light --remove --dry-run --snapshot new` ile alınan özeti aynı seçimde `--snapshot ÖZET` olarak geçebilirsiniz. Paketler veya sürümler değişmişse ilk kaldırma başlamadan işlem durur.
- Sürücüler ekranı `drivers --json` ile aygıtları okur. Arama ve OEM filtresi seçimi sıfırlar. Yedekleme öncesinde seçilen kaydın SHA-256 özeti güncel envanterle karşılaştırılır.
- Sürücü teklifleri Windows Update Agent üzerinden alınır. `drivers --cached --json` yalnızca önbelleği okur. `drivers --scan --json` çevrimiçi arama yapar. Kurulum tek bir güncel teklif ve açık onay gerektirir. Lisans onayı veya kullanıcı etkileşimi gereken teklifler Windows Update ekranına bırakılır.
- Sistem sağlığı ve açılış raporu Windows olay günlüklerini doğrudan okur. Erişim hatası ile boş sonuç ayrı gösterilir. Sağlık raporu her günlükte en yeni 1.000 kaydı değerlendirir.
- Geri yükleme noktası istenirse yeni kaydın sıra numarası ve adı doğrulanır. Windows yeni kayıt oluşturmadığında işlem hata verir. Gezgin yalnızca açıkça istendiğinde ve Windows Restart Manager tek bir yeniden başlatılabilir kabuk işlemi doğruladığında yeniden başlatılır.
- PowerShell derleme betiklerinde ve karşılaştırma testlerinde kullanılır. Paket içindeki uygulama bu betikleri çalıştırmaz.
- [Geçiş kararları](DECISIONS.md) uyarınca eski arayüz ve metin biçimi değişebilir. C# kaynakları ve testleri davranış karşılaştırması için depoda duruyor.
- **Ayarlar ve sürüm** ekranında PATH kaydı ve açılışta güncelleme indirme isteğe bağlıdır. Güncelleyici yalnızca GitHub’daki kararlı sürümün `WinOpt-Rust-win-x64.zip` dosyasını kabul eder. Boyutu ve SHA-256 özeti doğrulanan paket ayrı bir klasöre çıkarılır. Çalışan sürüm değiştirilmez. `apps update-check --json` sürüm ve paket özetini gösterir. `apps update-install --yes` paketi hazırlar. `apps update-open --expected SÜRÜM SHA256 --yes` yeniden doğrulanan paketi açar. Kararlı sürümden daha yenisine geçildiğinde `previous-version` kaydı oluşturulur. Önceki sürüm için bu komutlara `--previous` eklenir. İndirme ve açma yalnızca normal kullanıcıyla x64 üzerinde yapılabilir. Açılışta indirme etkin olsa bile paket kendiliğinden açılmaz.
- GPU yükü PDH sayacından, GPU sıcaklığı ekran kartı sürücüsünden okunur. CPU ve bellek için Windows sayaçları kullanılır. Grafikler son 60 ölçümü bellekte tutar. Eksik örnekler kesinti olarak gösterilir.
- Sensörlerde WMI ve GPU sürücüsü kullanılır. Doğrudan CPU paket sıcaklığı Intel Alder Lake ve Raptor Lake işlemcilerde ([aile 6, modeller 97, 9A, B7, BA, BF](https://github.com/torvalds/linux/blob/v6.12/arch/x86/include/asm/intel-family.h#L112-L117), onaltılık) denenir. İşlemcinin MSR ve paket sıcaklığı desteği bildirmesi ve PawnIO 2.2.0 kitaplığının doğrulanması gerekir. Sürücü kurulmaz. Yönetici izni gerekebilir. Diğer işlemcilerde LibreHardwareMonitor veya OpenHardwareMonitor WMI verisi gerekir.
- Tüm eylemlerin Windows üzerindeki gerçek uygulama ve geri alma döngüleri, yönetici izni gerektiren ölçümler ve farklı donanımlar hâlâ sınanmalıdır. Tam eşdeğerlik onayı verilmedi. Eski sürümün yerini kendiliğinden almaz.

## Doğrulama

`cargo test --manifest-path rust/Cargo.toml --test journal_cycle` komutu geçici bir katalog ve yalnızca teste ait yeni bir `HKCU\Software\WinOpt-Journal-Test-*` anahtarıyla gerçek yazma ve geri alma işlemlerini sınar. Testler aynı anahtardaki birden çok değeri, eski onayın reddedilmesini, kesintiyi ve sonradan değişen değerlerin korunmasını kapsar. Test sonunda anahtar ve geçici günlükler temizlenir.

Pil ve güç ekranı `battery --json` ile etkin planı ve altı ayarın priz ve pil değerlerini ayrı okur. Pil takılı değilken de planda saklanan pil değerleri gösterilir. Uyku ve güç raporları açıldığında `lab power --json` beş ayrı Windows sorgusu çalıştırır. Yetki hataları ilgili sorguda gösterilir.

Katalog ve profil seçimleri için Rust arayüzü önizlemede `--snapshot new` kullanır. Onaylanan komut, ayar tanımlarından, çözümlenmiş hedeflerden, değişecek değerlerin önceki durumundan ve varsa etkin güç planından üretilen SHA-256 özetini yeniden kontrol eder. Eski komutlar bu seçenek olmadan da çalışır.

Windows onarımı ekranı üç denetim ve iki onarım için aynı sabit DISM ve SFC komutlarını kullanır. Tüm işlemler yönetici yetkisi ve arayüzde onay gerektirir. Çalışan bir bakım işlemi tarama zaman aşımına bağlı değildir. Windows yüzde bildirmediğinde yalnızca geçen süre gösterilir. Çıkış kodu ve son araç çıktısı sonuçta yer alır.

`recovery points --json` Windows geri yükleme noktalarını okur. Erişim hatası, boş liste ve doğrulanmış noktalar ayrı gösterilir. `recovery enable --yes` tüm sürücüler için sistem korumasını başlatma isteği gönderir. Bu işlem ayrı onay gerektirir. `recovery point --yes` Windows'un oluşturma sıklığı ayarını değiştirmez. Dönen numara ve açıklama Windows'ta doğrulanmadan başarı bildirilmez.

Ayar yedekleri ekranı `profiles backups --json` ile eski ve yeni yedekleri listeler. `profiles diff DOSYA --json` farkları ve karşılaştırma özetini verir. Geri yüklemede `profiles restore DOSYA --expected ÖZET --yes` yedek veya mevcut ayarlar değişmişse işlemi durdurur. Değişiklik varsa yazmadan önce otomatik yedek oluşturulur. Yalnızca katalogdaki kullanıcı kayıt defteri değerleri kapsanır.

Karşılaştırma ve onay ekranları, değişen ayarlara göre fare yenilemesini, yeni oturum veya yeniden başlatma gereksinimini gösterir. JSON çıktısındaki `notices` alanı aynı bilgiyi taşır. WinOpt yinelenen ayar adlarını ve yazıldıktan sonra aynı biçimde okunamayacak değerleri ilk yazmadan önce reddeder. Geri yükleme sonrasında yalnızca doğrulanan değişiklikler için Windows'a bildirim gönderilir. Gezgin otomatik olarak kapatılmaz.

İki yönlü uyumluluk testi için depo kökünden `./rust/tests/Verify-Settings.ps1 -Cli ./rust/target/release/winopt-cli.exe -Core ./src/WinOpt.Cli/bin/Release/net10.0-windows10.0.19041.0/WinOpt.Core.dll` çalıştırın. Test mevcut eski derlemeyi ve .NET 10 SDK'yı kullanır. Her iki motorun geçici bir dizine kaydettiği yedekleri diğer motorla karşılaştırır, ayarları geri yüklemez. Taşınabilir Rust uygulaması bu araçlara ihtiyaç duymaz.

`cargo test --manifest-path rust/Cargo.toml --bin winopt-cli restore_preserves -- --ignored` geçici HKCU anahtarında karşılaştırma, otomatik yedek ve geri yükleme davranışını sınar.

Geri alma ekranı etkin kayıtları otomatik listeler. **İncele ve geri al** düğmesi önce adımları Windows'taki güncel değerlerle karşılaştırır. Önizleme geri alınabilecek adımları, zaten eski değerinde olanları ve engellenenleri gösterir. Engellenen adımlar yeniden denemek için kayıtta kalır.

Yarım kalan DNS işlemlerinde WinOpt, her adres ailesini ayrı denetler. Doğrulanmamış bir kayıtta önceki adresler veya hedef listenin başından itibaren yazılmış adresler tanınır. Farklı bir adres, beklenmedik DHCP geçişi ya da okunamayan değer varsa işlem durur. Önizlemeden sonra değişen değerler yeniden incelenmelidir.

İlk uygulaması doğrulanmamış adımlar ayrıca işaretlenir. Bu durum yazma veya doğrulama sırasında kesinti yaşandığında ortaya çıkabilir. WinOpt her adımı yeniden okur. Bir değer başka bir uygulama tarafından değiştirilmişse üzerine yazmaz.

Masaüstü ayarları uygulandığında ve geri alındığında ilgili değişiklikler Windows kabuğuna bildirilir. Fare ivmesi ayarları kayıt defterinden okunarak açık oturuma aktarılır. Bir değer eksik veya hatalıysa WinOpt varsayılan değer atamaz.

`journals --json` ayar gruplarını ve her kaydın SHA-256 özetini verir. Tek dosya için `--journal dosya.json` ekleyin. Arayüzün kullandığı canlı kontrolü komut satırından da çalıştırabilirsiniz.

```powershell
.\winopt.cmd revert --journal dosya.json --expected KAYIT_ÖZETİ --dry-run --snapshot new
.\winopt.cmd revert --journal dosya.json --expected KAYIT_ÖZETİ --snapshot ÖNİZLEME_ÖZETİ --yes
```

İkinci komutta ilk kontrolün ürettiği önizleme özetini kullanın. Kayıt içeriği veya adımlardan birinin geri alınabilirlik durumu değiştiyse işlem başlamaz. Özet dosyanın güvenilir bir kaynaktan geldiğini kanıtlamaz. Yalnızca kendi oluşturduğunuz kayıtları geri alın.

Geçici bir HKCU anahtarında uygulama, sonradan yapılan değişikliği koruma, kısmi geri alma ve arşivlemeyi sınamak için `cargo test --manifest-path rust/Cargo.toml --bin winopt-cli isolated_apply -- --ignored` çalıştırın. Test yalnızca kendisinin oluşturduğu anahtarı ve geçici günlük dizinini kullanır.

Geçerli kullanıcının Appx paketlerini Windows PowerShell'in salt okunur referans listesiyle karşılaştırmak için `cargo test --manifest-path rust/Cargo.toml --bin winopt-cli compare_appx_policy -- --ignored --nocapture` çalıştırın. Bu test paket kaldırmaz. Karşılaştırma sırasında Store başka bir uygulamayı güncellerse test yeniden çalıştırılmalıdır.

Etkin bir ağ bağlantısı olan Windows bilgisayarda servis listesini, ters bağımlılıkları ve bağdaştırıcı kaydını .NET ile karşılaştırmak için depo kökünden `./rust/tests/Verify-Windows.ps1 -Cli ./rust/target/release/winopt-cli.exe` çalıştırın. Betik geçici ağ kaydını siler ve adresleri konsola yazmaz. Bu denetimde kullanılan .NET karşılaştırması yalnızca test betiğindedir.

Windows üzerindeki ağ testleri, yerel bir TCP bağlantısının işlem kimliğini ve portlarını kontrol eder. IPv4 ve IPv6 ICMP testini ayrıca çalıştırmak için `cargo test --manifest-path rust/Cargo.toml --bin winopt-cli native_loopback -- --ignored` kullanın. Bu test yalnızca `127.0.0.1` ve `::1` adreslerine gider.

Standart testler Windows ayarlarını değiştirmez. GPU sayacını gerçek donanımda sınamak için `cargo test --manifest-path rust/Cargo.toml --bin winopt gpu::tests::pdh -- --ignored` çalıştırın. Görsel test için boş bir çıktı klasörünü `WINOPT_VISUAL_TEST` ile belirtip `cargo run --manifest-path rust/Cargo.toml --bin winopt --features image` çalıştırın. Bu özellik taşınabilir pakete dahil edilmez.
