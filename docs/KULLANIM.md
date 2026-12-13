# WinOpt kullanım rehberi

Windows ayarlarını incelemek, seçili değişiklikleri uygulamak ve geri almak için Türkçe WinUI 3 arayüzü ve komut satırı aracı.

[Ana sayfaya dön](../README.md)

## İlk kullanım

- **Genel bakış** ekranında CPU, RAM ve sistem diski kullanımını görebilirsiniz. **Ctrl+K** ile aramaya geçin ve bir ayar veya sayfa adı yazın. Sonucu açmak ayarı uygulamaz.
- **Kurtarma merkezi** desteklenen kullanıcı kayıt defteri ayarlarının yedeğini alır. Geri yüklemeden önce farkları inceleyin. Windows geri yükleme noktaları ayrıca yönetilir. Bu işlemler kişisel dosyaları yedeklemez.
- **Profiller** ekranında hazır bir profil seçin veya kendi seçiminizi JSON olarak saklayın. Değişiklik listesini inceleyip onaylayın. Desteklenen değişikliklerin kaydı **Geri Al** bölümündedir.
- **Sistem sağlığı** ekranında önce bulguları okuyun. DISM ve SFC işlemleri yönetici izni ister. **Güvenlik merkezi** güvenlik bileşenlerinin durumunu gösterir.
- **Sürücüler** ekranında sürücüleri inceleyebilir ve seçtiğiniz OEM paketlerini dışa aktarabilirsiniz. **Ağ trafiği** ekranında bağdaştırıcı bilgilerini JSON olarak dışa aktarabilirsiniz.

## Geri alma

**Geri Al** ekranında bir kayıt seçin ve geri dönecek ayarları inceleyin. WinOpt her adımda önceki değeri geri yükledikten sonra yeniden okur. Bir adım başarısız olursa tamamlandığı kaydedilen adımlar sonraki denemede atlanır. Hata mesajını okuyup kalan adımları tekrar deneyebilirsiniz. Kayıt klasöründeki dosyaları düzenlemeyin.

Geri alma kayıtları kişisel dosyaların yedeği değildir. Silinen dosyalar, kaldırılan uygulamalar ve Windows bakım araçlarının yaptığı onarımlar bu kapsamın dışındadır.

## Sistem sağlığı ve olay geçmişi

**Sistem → Sistem sağlığı** son 7 günün kayıtlarını açar. Son 24 saati veya 30 günü seçebilirsiniz. **Yenile** seçilen dönemi tekrar okur. Bu ekranı açmak bakım veya onarım başlatmaz.

- **Sistem hataları** Windows Sistem günlüğündeki kritik olayları ve hataları kapsar. **Uygulama olayları** Uygulama günlüğündeki Application Error 1000 ve Application Hang 1002 kayıtlarını gösterir. Her çökme veya donma bu kaynaklara kaydedilmeyebilir.
- **Olay geçmişi** içinde türe göre filtreleyin, uygulama adı, kaynak veya tam olay numarası arayın. En çok tekrarlanan üç grup filtreye göre değişir. Üst kartlar ve öneriler seçilen dönemin tamamına aittir.
- **Kararlılık tahmini** için her kritik sistem kaydı 20, diğer sistem hataları 2, uygulama olayları 5 ağırlık taşır. WinOpt toplamı gün sayısına böler, en yakın tam sayıya yuvarlar ve 100’den çıkarır. Sonuç 0 ile 100 arasındadır. Kayıtlar silinmişse veya bilgisayar dönemin bir bölümünde kapalıysa tahmin yüksek çıkabilir. Bu değer yalnızca WinOpt’un kayıtlı olaylara dayalı göstergesidir.
- Her günlükten en yeni 1.000 eşleşme okunur. Daha fazla kayıt varsa veya günlük tam okunamazsa puan gösterilmez. Uygulama adları dosya yolu olmadan gösterilir. WinOpt bu geçmişi ayrı bir dosyaya kaydetmez.
- **Öneriler** belirli depolama, donanım, beklenmeyen kapanma ve başlangıç sürücüsü olaylarıyla tekrarlayan uygulama sorunlarını dikkate alır. Nedeni doğrulamak için Olay Görüntüleyicisi’nde aynı saate ait kayıtları inceleyin.

## Sürücü güncelleme

**Sürücüler → Windows Update sürücüleri** altında elle arama yapabilir veya sayfa açıldığında taramayı etkinleştirebilirsiniz. Uygun paketi seçip yönetici olarak onaylayın. WinOpt teklifin kimliğini ve revizyonunu yeniden doğrular. Etkileşim veya lisans onayı isteyen paketler için Windows Update’i kullanın. Sürücü kurulumu Geri Al kapsamı dışındadır. Windows otomatik yeniden başlatılmaz.

## Ölçüm

### Ağ ve bağlantı · 0.7.0

- **Bağlantı kalitesi → Yerel ağ ve internet** seçiliyken **Başlat** düğmesine basın. WinOpt, 20 tur boyunca doğrulayabildiği yerel IPv4 ağ geçidine ve 1.1.1.1 adresine aynı anda ping gönderir. Uygun bir geçit bulunmazsa yalnızca internet hedefini ölçer. Yanıt gelmemesi tek başına bağlantı kesintisini göstermez. Bazı ağlar ping isteklerini filtreler.
- **Medyan** tipik gecikmeyi, **P95** gecikmelerin yaklaşık %95’inin altında kaldığı değeri gösterir. **Jitter** için art arda yanıt alınan turların mutlak gecikme farklarının ortalaması kullanılır.
- **Bufferbloat** için önce boşta testi çalıştırın. Bağlantıyı değiştirmeden hattınızı dolduracak bir indirme veya yükleme başlatın ve ilgili testi 10 dakika içinde tamamlayın. Her aşama 1.1.1.1 adresine 20 ping gönderir. WinOpt yük oluşturmaz. Rapor gecikme farkını milisaniye, kayıp farkını yüzde puan olarak gösterir. Trafik artışı hattın doyduğunu garanti etmez.
- **Ağ trafiği** seçilen bağdaştırıcının son 60 örneğini ortak ölçekte gösterir. Zirveler ve aktarılan veri miktarı izleme oturumuna aittir. Bağdaştırıcı değiştiğinde, sayaç geriye gittiğinde veya listeyi yenilediğinizde sıfırlanır.
- **DNS ve ağ testi** son 20 tamamlanan testin DNS özetini `%LOCALAPPDATA%\WinOpt\dns-history.json` içinde tutar. Geçmişe IP adresi veya bağdaştırıcı adı yazılmaz. Önceki testle medyan farkı yalnızca aynı katalog sağlayıcısı, tur sayısı ve alan adı sayısı için gösterilir. VPN veya DNS sorgularına müdahale algılandıysa fark gösterilmez. Aynı ağda aldığınız sonuçları karşılaştırın. Geçmişi bu ekrandan onay vererek silebilirsiniz.

### Diğer ölçümler

**Isıl kısıtlama** raporu 10 örnek alır. Intel GPU alanlarındaki sınır nedenleri sürücü desteğine bağlıdır. ACPI bölgeleri işlemci çekirdeği sıcaklığı olarak yorumlanmamalıdır.

**Ölçüm merkezi** menüsünden bir rapor seçin. IPv4 ve IPv6 çıkış testleri yalnızca Başlat düğmesiyle Cloudflare hedefine 12 ping gönderir. UDP çıkışı ICMP rotasının kanıtı değildir. Sistem günlüğü, disk sayaçları ve güç istekleri izin veya donanım desteği gerektirebilir.

**Önce / sonra** testi 15 saniye sürer. Aynı iş yükü ve güç planıyla tekrarlayın. En yeni iki ölçüm karşılaştırılır. Son 20 kayıt `%LOCALAPPDATA%\WinOpt\measurements.json` içinde tutulur. Örnek aralığı basit bir değişkenlik göstergesidir. FPS ölçümü için Oyun ölçümü sayfasını kullanın.

**Otomatik oyun profili** için Oyun ölçümü sayfasında Oyun veya Rekabetçi oyun seçin. Çalıştırılabilir dosyayı seçip kapsamı onaylayın. WinOpt dosyayı başlatmaz. Tam yoluyla eşleşen ilk erişilebilir işlemi izler. Başlatıcı yerine oyunun kendi dosyasını seçin. Ayarlar kullanıcı genelinde değişir ve oyunu yeniden başlatmayı gerektirebilir. Oyun kapandığında veya izlemeyi durdurduğunuzda geri alma denenir. Kesinti olursa sonraki açılışta Geri Al kayıtlarını kontrol edin. Sonradan değiştirilmiş değerler atlanabilir.

**Güç yönetimi** altında etkin planın işlemci Boost, PCI Express ve USB tercihlerini ayrı ayrı karşılaştırabilirsiniz. Desteklenmeyen değerler atlanabilir. Priz ve pil ayarları farklıdır.

**Canlı izleme** her ölçümde işlemci ve ekran kartı için ayrı ayrı en yüksek sıcaklığı gösterir. WinOpt, işlemciyi yerleşik [LibreHardwareMonitorLib](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/tree/v0.9.6) ile sorgular. Ayrı bir izleme uygulaması açmanız gerekmez. Bazı işlemcilerde PawnIO sürücüsü ve uygun erişim izinleri gerekir. WinOpt sürücü kurmaz.

[PawnIO](https://pawnio.eu/) yüklüyken CPU sıcaklığı görünmüyorsa **Yönetici olarak yeniden başlat** düğmesini kullanıp **Canlı izleme** sayfasını tekrar açın.

LibreHardwareMonitor veya OpenHardwareMonitor tarafından WMI üzerinden yayımlanan sensörler de okunur. GPU için bu sensörler yoksa Windows grafik sürücüsü sorgulanır. İşlemcinin sıcaklık sınırına kalan fark ölçüme katılmaz. Duraklattığınızda veya sayfadan çıktığınızda son sorgu tamamlanınca sensör bağlantısı kapanır.

**Oyun ölçümü** ekranında [PresentMon](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) ile kayıt alın veya CSV açın. Canlı kayıt için ek izin gerekebilir. İki kaydı karşılaştırırken aynı sahneyi, çözünürlüğü ve grafik ayarlarını kullanın.

## Taşınabilir sürüm

**Görünüm ve sürüm** ekranında güncellemeyi elle denetleyebilir veya açılışta otomatik indirmeyi etkinleştirebilirsiniz. Bu işlem için x64 sürümünü normal kullanıcı olarak çalıştırın. 0.3.1 paketindeki güncelleyici GitHub CLI kullanır. 0.3.2 ve sonrasında GitHub hesabı gerekmez. Paket SHA-256 ile doğrulanır. Uygulama içinden yükseltme yaptıysanız önceki sürümü aynı sayfadan tekrar indirip açabilirsiniz. Bu işlem Windows ayarlarını değiştirmez. İsterseniz [sürümlerden](https://github.com/Shidori5417/WinOpt/releases/latest) elle indirin.

WinOpt SHA-256 özetini GitHub ile karşılaştırır ve yeni paketi `%LOCALAPPDATA%\WinOpt\Versions` altında ayrı bir klasöre çıkarır. Açık uygulama kapanmaz. Yeni sürümü açtıktan sonra varsa kısayolunuzu yeni konuma yönlendirin.

## Ayarlar ve bakım

- Gizlilik, ağ ve kişiselleştirme ayarlarının mevcut durumunu gösterir.
- Performans bölümünde pencere efektlerini yönetir ve beş saniyelik CPU ve RAM ölçümlerini karşılaştırır.
- Gaming bölümünde Oyun Modu ve Game Bar kaydını yönetir. Önceden kişiselleştirmede bulunan iki kayıt ayarı aynı kimliklerle Gaming bölümüne taşındı.
- Güç Yönetimi, standart planları, ekran ve uyku sürelerini ve en yüksek işlemci durumunu yönetir. Pil seçenekleri yalnızca pil algılandığında kullanılabilir.
- Uygulama öncesinde değişiklikleri listeler ve geri alma kaydı tutar.
- WinGet üzerinden uygulama kurulumlarını ve güncellemelerini yönetir.
- Debloat, mevcut hesaba kayıtlı isteğe bağlı Windows uygulamalarını tarar.
- **Disk analizi** ekranında yerel sabit sürücüdeki bir klasörü seçin veya tam yolunu yazın. **Analiz et** ile salt okunur tarama başlatın. **Durdur** ile iptal edebilirsiniz.
  - **Klasör boyutu haritası** üzerinde her kutunun alanı dosyaların toplam boyutuyla orantılıdır. Bir klasöre tıklayarak içine girin, **Üst klasör** ile geri dönün. Doğrudan seçili klasörde bulunan dosyalar ayrı hesaplanır. **Listeyi göster** ile küçük klasörler dahil tüm satırları ve yüzdeleri görebilirsiniz.
  - **Büyük dosyalar** görünümünde ada veya uzantıya göre arayın, dosya türünü seçin ve sonuçları boyut, tarih veya uzantıya göre sıralayın. Toplam boyut filtreyle eşleşen tüm dosyaları kapsar. Her sayfada en çok 200 sonuç gösterilir. Dosya boyutu eşiği varsayılan olarak 100 MiB’dir ve haritayı etkilemez.
  - **Yinelenenleri bul** seçeneğini tarama öncesinde işaretleyin. Aynı boyuttaki boş olmayan dosyalar SHA-256 ile yerel olarak karşılaştırılır. Birden çok sabit bağlantısı olan dosyalar karşılaştırılmaz. Fazladan boyut her grupta bir kopya tutulduğu varsayılarak hesaplanır. Otomatik silme yapılmaz.
  - **Yinelenen dosyalar** görünümünde ad veya yol arayın. Grupları fazladan alan, kopya sayısı veya ada göre sıralayın. Bir gruptaki yolları ve tarihleri karşılaştırıp korunacak kopyayı seçin. **Grubu TXT’ye aktar** seçimi yalnızca yeni bir inceleme dosyasına yazar. Dosyalar korunmaya alınmaz veya silinmez. Rapor tam yolları içerir.
  - Bağlantı noktaları, sistem, çevrimdışı ve şifreli öğeler atlanır. Boyutlar dosya uzunluklarıdır. Sıkıştırılmış dosyalar ve sabit bağlantılar nedeniyle diskte kullanılan fiziksel alan farklı olabilir.
- Depolama, sabit sürücülerin kapasitesini ve boş alanını gösterir. Varsayılan temizlik yalnızca mevcut hesabın `%LOCALAPPDATA%` altındaki Temp, CrashDumps (yalnızca .dmp) ve D3DSCache klasörlerini kapsar. Hem oluşturulma hem son değiştirilme tarihi seçilen 7, 14 (varsayılan) veya 30 günlük eşikten eski dosyalar listelenir.
- **Tarayıcı önbelleklerini dahil et** seçeneği Chrome, Edge, Brave, Firefox ve Zen'in standart yerel profillerindeki tanınan HTTP önbellek dosyalarını aynı yaş sınırıyla tarar. Temizliğin başlangıcında açık görünen tarayıcılar atlanır. Çerezler, parolalar ve oturumlar hedeflenmez.
- **Önerilenleri seç** mevcut seçimi, görünür geçici dosyalar arasında 30 günden eski ve en az 1 MiB boyutundaki en büyük 100 `.tmp` dosyasıyla değiştirir. Düğme dosya silmez. Önizlemede her yolu kontrol edin.
- **Temizlik geçmişi** sonuçları `%LOCALAPPDATA%\WinOpt\CleanupHistory` altında saklar. Tarih, yaş filtresi, kategoriler, silinen dosya sayısı ve boyutu ile atlanan dosya sayısı kaydedilir. Geçmişten dosya kurtarılamaz.
- Dosyaları tek tek veya kategoriye göre seçip **Önizle** ile inceleyin. Onay ekranı ilk 100 yolu ve tüm seçimin toplamını gösterir. **Kalıcı olarak sil** tüm seçimi işler. Silme Geri Dönüşüm Kutusu'nu atlar ve geri alınamaz. Kilitli, değişmiş veya erişilemeyen dosyalar atlanır. Gösterilen boyut, diskte açılacak alanın kesin ölçümü değildir.
- Başlangıç, Run kayıtlarını ve başlangıç klasörlerini listeler. Kendi hesabınızda desteklenen kayıtları etkinleştirebilir veya devre dışı bırakabilirsiniz. Komutlar ve dosyalar silinmez. Ortak kayıtlar ve bilinmeyen durumlar salt okunurdur. Diğer uygulamalar için Windows başlangıç ayarları bağlantısını kullanın.
- Servisler, Windows servislerinin durumunu ve başlangıç türünü gösterir. Katalogdaki 25 isteğe bağlı servisten sisteminizde bulunanlar için yönetici yetkisiyle otomatik, gecikmeli otomatik, elle veya devre dışı seçilebilir. Servisler anında başlatılmaz veya durdurulmaz.
- Her iki sayfada grup ve duruma göre filtreleyin. Birkaç satırı işaretleyin veya **Düzenlenebilirleri seç** ile görünen düzenlenebilir kayıtları seçin. Filtre değiştiğinde seçim temizlenir. Zaten hedef durumda olanlar atlanır.
- **Önizle** ile etkileri ve servis bağımlılıklarını inceleyin. **Uygula** ile onaylayın. İşlemler tek tek uygulanır. Bir işlem başarısız olursa başarılı değişiklikler tek bir **Geri Al** kaydından geri döndürülebilir.
- DNS yanıt süresini, ping değerlerini ve paket kaybını ölçer.

## Oyun kütüphanesi ve ölçüm geçmişi (0.6.0)

1. **Optimizasyon → Oyun kütüphanesi** ekranını açın. WinOpt yerel Steam kütüphanelerini, Epic Games kurulum kayıtlarını ve sabit disklerin kökündeki `XboxGames` klasörlerini okur. Özel konumlar ve birden çok çalıştırılabilir dosyası olan oyunlar için **Oyun ekle** veya **.exe seç** ile asıl oyun dosyasını gösterin.
2. **Oyun** veya **Rekabetçi oyun** profilini seçip **Profili kaydet** düğmesine basın. Kayıt yalnızca oyun adı, dosya yolu ve profil seçimini saklar. **Kaydı kaldır** oyun dosyalarına dokunmaz.
3. Her oturum için **İzlemeyi başlat** ile ayarları inceleyip onaylayın, ardından oyunu normal şekilde açın. WinOpt açıkken ilk eşleşen işlem izlenir. Oyun kapanınca veya **Durdur** seçilince değişiklikler geri alınmaya çalışılır. Kesinti olursa **Geri Al** kayıtlarını kontrol edin.
4. **FPS ve geçmiş** üzerinden açık oyunu seçerek 30 saniye ölçün veya PresentMon CSV dosyasını açın. İzleme tek başına FPS kaydı başlatmaz. Son 30 ölçümün özeti bu Windows hesabında saklanır. Aynı dosya adına sahip uygulamaların sonuçları karşılaştırılabilir. Farklı oyunlar aynı dosya adını kullanabiliyorsa referansı dikkatle seçin.
5. Grafik, kare sırasına göre 60 bölümün her birindeki en uzun aralığı gösterir. 50 ms ve medyanın iki katından da uzun aralıklar olası takılma olarak sayılır. **Raporu kaydet** seçili ölçümü ve varsa karşılaştırmayı TXT dosyasına yazar.
6. **Yük analizi** ile Ölçüm merkezinde testi başlatın ve oyuna dönün. Beş örneğin en az dördünde CPU veya bellek %90’a, en yoğun GPU motoru %95’e ulaşırsa ilgili yük belirtilir. Ölçüm sistem geneline aittir. Tek başına darboğaz teşhisi sağlamaz.

## Genel bakış ve gezinme (0.5.0)

İşlemci ve bellek grafikleri sayfa açıkken en fazla 60 ölçüm gösterir. Disk doluluğu ve boş alan sayfa açıldığında okunur. **Canlı izleme** ekranında GPU grafiğine yalnızca yeni bir sayaç değeri geldiğinde örnek eklenir.

Sol menüdeki beş grubu açıp kapatabilirsiniz. Arama, kapalı gruplardaki sayfaları da bulur. Açık sayfayı kaydetmek için üstteki yıldızı, kaydedilen sayfalara gitmek için **Favoriler** menüsünü kullanın. Yıldıza tekrar basmak sayfayı favorilerden çıkarır.

Ana sayfada son ziyaret edilen dört farklı araç görünür. **Görünüm ve sürüm → Son kullanılanları temizle** ile bu listeyi sıfırlayabilirsiniz. Uygulama kapandığında liste silinir, favoriler kalır.

## Akıllı optimizasyon (0.4.0)

**Genel bakış → Bilgisayarımı analiz et** ile yerel taramayı açın. Kullanım amacını değiştirdiğinizde önceki seçimler temizlenir. **Analiz et** ile tekrar tarayın. İki saniyelik süreç örneği anlık yükü gösterir. Uzun ölçüm için **Süreçleri ölç** bağlantısından Ölçüm merkezini açın. Başlangıç kayıtlarını ayrıca inceleyebilirsiniz. Tarama hiçbir süreci kapatmaz.

Profilin zaten etkin, uyumsuz veya okunamayan ayarları önerilmez. Dikkat gerektiren seçenekler ve geçerli yetkiyle uygulanamayan ayarlar atlanır. Listede istediğiniz satırları seçip **Denetle ve önizle** ile etkilerini kontrol edin. **Vazgeç** işlemi iptal eder. Onaylanan değişiklikler **Geri Al** bölümünden incelenebilir.

## Geliştirme

Windows x64 ve .NET 10 SDK ile proje kökünde aşağıdaki komutları çalıştırın. İlk derleme NuGet paketlerini indirir.

```powershell
dotnet build WinOpt.slnx
dotnet test tests/WinOpt.Core.Tests --no-build
.\winopt.cmd validate
.\winopt.cmd audit
```

Taşınabilir paket için `scripts\Publish-Portable.ps1` betiğini çalıştırın. ZIP ve SHA-256 dosyası `artifacts` altında oluşur.

Arayüzü başlatmak için `dotnet run --project src/WinOpt.App` komutunu kullanın. Uygulama yönetimi için WinGet gerekir.

## Kullanım

Yeni modülleri incelemek ve bir değişikliği önizlemek için

```powershell
.\winopt.cmd audit --catalog performans,gaming,guc
.\winopt.cmd measure
.\winopt.cmd debloat
.\winopt.cmd startup
.\winopt.cmd storage
.\winopt.cmd storage --details
.\winopt.cmd storage --browsers
.\winopt.cmd storage --history
.\winopt.cmd services
.\winopt.cmd services --only WSearch,Spooler --details
.\winopt.cmd startup --only Steam --details
.\winopt.cmd debloat --only Microsoft.YourPhone
.\winopt.cmd debloat --profiles
.\winopt.cmd debloat --profile gaming
.\winopt.cmd debloat --history
.\winopt.cmd apply --catalog guc --only power.sleep.ac.30 --dry-run
```

### Debloat

Katalog 40 uygulamayı kapsar. Hazır profil menüsünden bir profil seçin. **Seçimi değiştir** mevcut işaretlerin yerine bu profile uyan, kurulu ve kaldırılabilir uygulamaları işaretler. Filtreler sıfırlanır. Eşleşme yoksa düğme devre dışıdır. Bu adım hiçbir uygulamayı kaldırmaz.

| Profil | CLI kimliği | Seçim kapsamı |
|---|---|---|
| Haber ve öneriler | `light` | Haberler, Hava Durumu, İpuçları ve Geri Bildirim Merkezi |
| Oyuncu | `gaming` | Haberler, Hava Durumu, İpuçları, Telefon Bağlantısı, Solitaire ve Copilot. Xbox ve Game Bar korunur. |
| Ofis | `office` | Xbox, Game Bar, Xbox Konsol Yardımcısı ve Solitaire |
| Alternatif medya oynatıcı | `media` | Medya Oynatıcı ve Filmler ve TV |
| Eski 3B araçları | `legacy` | Karma Gerçeklik Portalı, 3B Görüntüleyici ve 3D Builder |

**Kaldırma geçmişi** bu hesapta WinOpt üzerinden başlatılan işlemleri en yeniden eskiye gösterir. Zaman, paket ailesi, sürüm, seçim kaynağı, sonuç ve varsa hata bilgisi `%LOCALAPPDATA%\WinOpt\DebloatHistory` altında tutulur. Profili elle düzenlerseniz kaynak “Elle seçim” olur. İptal edilen önizlemeler geçmişe yazılmaz. “Doğrulanmadı” görünen bir işlemden sonra kataloğu yeniden tarayın. Geçmişteki Store bağlantıları uygulama verilerini yedeklemez.

Debloat komutu yalnızca tarama ve önizleme yapar. Arayüzde **Debloat** sayfasında uygulamaları kendiniz işaretleyin. **Seçimi incele** düğmesi, filtre dışında kalan seçimler de dahil olmak üzere kaldırılacak uygulamaları ve olası etkilerini gösterir. Son onaydan önce vazgeçebilirsiniz. **Sonrakileri durdur** devam eden paketin bitmesini bekler.

Yalnızca mevcut hesaptaki tanımlı Store paketleri kaldırılabilir. Diğer kullanıcılar ve yeni hesapların varsayılan paketleri etkilenmez. Kaldırma, yerel verileri silebilir ve **Geri Al** kapsamı dışındadır. Önemli verilerinizi önceden yedekleyin. Yeniden kurmak için **Yalnızca kurulu** filtresini kaldırıp **Store’da aç** bağlantısını kullanın. Mağaza erişimi, uygulamanın bulunabilirliği ve verilerin geri gelmesi garanti edilmez.

### Performans, oyun ayarları ve güç yönetimi

Performans sayfasında ilk ölçüm oturum boyunca bellekte tutulur. Aynı iş yükü altında tekrar ölçün. CPU farkı yüzde puan, RAM farkı GiB cinsindendir. Bu ölçüm FPS veya oyun performansını doğrudan göstermez.

Oyun ayarları sayfasında **Oyun seç (.exe)** ile oyunun çalıştırılabilir dosyasını seçin. Dosya çalıştırılmaz. Bir GPU tercihi seçip onaylayın ve oyunu yeniden açın. Windows ve sürücü desteğine göre sonuç değişebilir. Diğer grafik seçenekleri sonradan değiştirilirse geri alma bunların üzerine yazmaz.

Güç planını önce uygulayın. Ardından etkin planda süreleri ve işlemci üst sınırını seçin. İşlemci sınırı CPU kullanım yüzdesi değildir. Geri alma, başka bir plan etkin olsa bile ilk planın ayarlarını geri yükler.

`audit` mevcut ayarları okur. Değişiklik yapmadan önce `apply --dry-run` ile planı inceleyin. Bazı işlemler yönetici yetkisi gerektirir. Geri alma kayıtları ayar değişikliklerini kapsar. Uygulama kurulumları ve güncellemeleri ayrı yönetilir.
