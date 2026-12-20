# <img src="rust/assets/WinOpt.png" width="38" alt=""> WinOpt · Rust

Windows x64 için Türkçe, taşınabilir sistem izleme ve ayar aracı. Performansı ölçün, ayarları değiştirmeden önce etkilerini inceleyin ve desteklenen değişiklikleri geri alın.

[![Windows derlemesi](https://github.com/Shidori5417/WinOpt/actions/workflows/ci.yml/badge.svg?branch=ui-engine)](https://github.com/Shidori5417/WinOpt/actions/workflows/ci.yml?query=branch%3Aui-engine)
[**Kullanım rehberi**](rust/MAP.md) · [Arayüz kararları](rust/ARAYUZ.md) · [Kararlı C# sürümü](https://github.com/Shidori5417/WinOpt/tree/main)

## WinOpt UI · 1.9.9

**Profil testi** paketli analiz motorunda dört kullanım amacı için iptal ve yeniden deneme döngülerini kapsar. Görsel test, Profiller ekranını kaydetmeden önce analiz yanıtını bekleyebilir.

**Oyun oturumu kurtarma** için WinOpt açılırken bekleyen kayıtları kontrol eder. Uyarıdan Oyun kitaplığına gidip Durum ve Oturumu kurtar seçeneklerini kullanabilirsiniz.

**DNS testi** yanıt oranı ve P95 gecikmesini gösterir. **Disk temizliği** geçmişinde kategori bazında sonucu, **Donanım** ekranında önceki başarılı taramaya göre değişen bileşen bilgilerini inceleyebilirsiniz.

**Kare süreleri → Tekrarlı ölçümler** aynı kaynak ve kayıt türündeki üçer koşunun medyanlarını karşılaştırır. Sahne ve çözünürlüğü kontrol ettikten sonra ayrı bir seri raporu kaydedebilirsiniz.

**Profiller → Analiz et** önerinin nedenini ve ölçüm saatini gösterir. Otomatik modda 8 GiB üzerindeki sistemlerde RAM kullanımı %85’e ulaşırsa WinOpt yarım saniye sonra yeniden ölçer.

Bu dalda **winopt.exe** doğrudan WinOpt’un Direct3D 11 motoruyla açılır. 34 ekranın tamamında aynı pencereyi kullanın. **Ctrl+K** ile ekran veya ayar arayın. Grafik sürücüsü kullanılamadığında yazılımsal çizim (WARP) devreye girer.

**Ayarlar ve sürüm → Durumu göster** ile çalışan kopyayı, kurulumu, Başlat kısayolunu ve terminalin PATH hedefini karşılaştırın. Aynı bilgiyi terminalde winopt path ile görebilirsiniz. Güncellemeden sonra eski yolu görüyorsanız yeni bir terminal açın.

Menü başlıklarına tıklayarak grupları daraltın. **Ctrl+K** kapalı gruplarda da arar. **Bildirimler** arka planda sonuçlanan işlemlerin ekranlarını açar. Devam eden görevleri pencerenin altında izleyebilirsiniz.

### Hızlı görünüm

**Esc** ile hızlı görünümden çıkın. **F12** ile tam arayüz ve hızlı görünüm arasında geçin. **Genel bakış** veya **Ayarlar ve sürüm** ekranındaki **Hızlı görünüm** düğmesini de kullanabilirsiniz. İşlem veya onay beklerken geçiş kapalıdır. Hızlı görünümde başlamak için `winopt.exe --ui` veya `winopt.exe --ui-preview` kullanın.

F4 ile aynı hızlı öneriyi almak için `winopt analysis oyun --brief --json` kullanın. Sistem özeti için `--brief` seçeneğini kaldırın. Tam arayüzdeki analizlerin başlangıç, iptal ve yanıt durumları yerel `%LOCALAPPDATA%\WinOpt\Rust\session.log` dosyasına kaydedilir. Profil adı ve rapor içeriği kayda girmez.

| Ekran | İşlev |
| --- | --- |
| **F1** Genel bakış | Bellek ve sistem diskinde kullanılan veya boş kapasiteyi gösterir. |
| **F2** Canlı izleme | CPU, RAM ve GPU yükünün son 60 ölçümünü ve erişilebilen sıcaklıkları gösterir. **Geçmişi sıfırla** ile duraklatma ve güç tercihlerini koruyarak yeni ölçüme başlayın. Düşük güç modunda işlemci ve bellek 3, GPU 6 saniyede bir ölçülür. |
| **F3** Ayar denetimi | Altı kategoriyi tarar. Uygulanmış, eksik ve okunamayan ayarları ayrı listeleyebilirsiniz. Sağ ve sol oklarla kategori değiştirebilirsiniz. |
| **F4** Profiller | Kaynak ölçümünü beklemeden kullanım amacınıza uygun bir profil önerir. Eksik analizleri ve atlanan ayarları açıklar. Oklarla önerilerin risk ve izin ayrıntılarını inceleyin. |
| **F6** Tüm araçlar | 34 ekranın tamamına erişim sağlar. **A–Z sırala** ile araçları Türkçe alfabetik sıraya koyun. Sayfa değiştirmek için tekerleği veya Page Up ve Page Down tuşlarını kullanın. Sayfa numarasına basarak doğrudan geçin. |
| **F7** Sistem sağlığı | Son 1, 7 veya 30 günün olaylarını özetler. Olayları kritik, sistem, çökme veya donma türüne göre filtreleyin. Kısmi raporlarda puan göstermez. |
| **F8** Donanım | Sekiz bileşen kategorisini listeler. Uzun değerler pencereye göre satırlara bölünür. Oklarla kategori ve satır değiştirin. |

**Ayarları yönet** ve **Profili incele** aynı pencerede ilgili ekranı açar. Bu geçiş ayarları otomatik uygulamaz. Değişiklikleri önizleyip onaylamanız gerekir.

Başlangıçta tam arayüzün tema ve düşük güç tercihleri kullanılır. **T** açık pencerenin temasını değiştirir. **F5** genel bakış, ayar denetimi, sistem sağlığı ve donanım ekranlarını yeniler. **Tab** ve **Shift + Tab** ile odağı taşıyın, **Enter** veya **Boşluk** ile seçin.

[WinOpt UI](rust/winopt-ui) tam arayüzde egui yerleşimlerini dokulu üçgenler halinde çizer. Hızlı görünümde metinler DirectWrite ve Direct2D ile çizilir. İki görünüm de aynı Direct3D 11 altyapısını kullanır. Windows animasyonları kapalıyken de canlı veriler yenilenir. Aşağıdaki indirme bağlantıları son kararlı sürüme gider.

## Windows x64 için kararlı sürüm

[**WinOpt-Setup.exe**](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-Setup.exe) · [Taşınabilir ZIP](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-Rust-win-x64.zip) · [Sürüm notları ve SHA-256](https://github.com/Shidori5417/WinOpt/releases/latest)

**Kurulum** için EXE dosyasını normal kullanıcı olarak çalıştırın. Onayladığınızda Başlat menüsüne **WinOpt Rust** eklenir. **Win + R** veya yeni bir terminalde `winopt` yazın. Daha önce WinOpt tarafından kaydedilen komut Rust sürümüne geçer. Önceki dosyalar korunur.

**Güncellemeler** doğrulandıktan sonra kurulu kopyanın Başlat kısayolu ve etkin komut kaydı yeni sürüme geçer. Açık pencere kapanmaz. Komutu **Ayarlar ve sürüm** ekranından kaldırabilirsiniz.

**Taşınabilir kullanım** için ZIP dosyasını tamamen çıkarıp `winopt.exe` dosyasını açın. Otomatik PATH kaydı yapılmaz. Her iki paket de .NET gerektirmez.

![WinOpt Kare süreleri ekranında örnek FPS, yüzde 1 düşük FPS ve P99 değerleriyle kare süresi grafiği](rust/assets/kare-sureleri.png)

*Kare süreleri ekranındaki değerler örnek bir CSV kaydına aittir.*

## Kaynak koddan derleme

Windows x64 üzerinde kararlı Rust araç zinciri, Visual Studio C++ derleme araçları ve Windows SDK ile PowerShell’de çalıştırın. [MinGW-w64 seçeneği](rust/MAP.md#windows-x64-üzerinde-derleme) de desteklenir.

```powershell
git clone --branch ui-engine --single-branch https://github.com/Shidori5417/WinOpt.git WinOpt-Rust
cd WinOpt-Rust
cargo build --manifest-path rust/Cargo.toml --locked --bins
.\rust\winopt.cmd
```

Rust başlatıcısı **`rust\winopt.cmd`** dosyasıdır. Depo kökündeki `winopt.cmd` C# sürümünü açar.

Doğrudan çalıştırma seçenekleri

```powershell
.\rust\target\debug\winopt.exe
# Hızlı görünüm
.\rust\target\debug\winopt.exe --ui
# Yazılımsal çizim (WARP)
.\rust\target\debug\winopt.exe --warp
```

## İlk deneme

1. **Genel bakış** ekranında işlemci, bellek, GPU ve disk durumunu inceleyin.
2. **Ctrl+K** ile bir ayar bulun. Seçim yaptığınızda alttaki çubuk, riskli ve yönetici izni gerektiren ayarları sayar.
3. **Ctrl+Enter** ile değişiklikleri inceleyin. **Vazgeç** ile hiçbir ayarı değiştirmeden çıkabilirsiniz.
4. Uygulama sonrasında **Geri alma kaydını incele** ile ilgili kaydı açın. Geri alma için ayrıca onay gerekir.

| Amacınız | Açılacak ekran |
| --- | --- |
| Donanım yükünü ve sıcaklıkları izlemek | Canlı izleme |
| Oyun performansını iki ölçüm arasında karşılaştırmak | Kare süreleri |
| Açılışta çalışan uygulamaları düzenlemek | Başlangıç |
| Büyük ve yinelenen dosyaları bulmak | Depolama |
| DNS gecikmesini karşılaştırmak | DNS testi |

> [!IMPORTANT]
> Geri alma yalnızca desteklenen değişiklikleri kapsar. Kalıcı olarak silinen dosyaları ve kaldırılan uygulama verilerini geri getirmez. Sıcaklık ölçümleri donanım, sürücü ve erişim iznine bağlıdır.

## Komut satırı

Bu komutlar sistem ayarlarını değiştirmez.

```powershell
.\rust\winopt.cmd validate
.\rust\winopt.cmd list --catalog gizlilik
.\rust\winopt.cmd sensor-data
```

<details>
<summary>Testleri çalıştırma ve taşınabilir paket oluşturma</summary>

Depo kökünde çalıştırın.

```powershell
cargo test --manifest-path rust/Cargo.toml --locked --all-targets
cargo clippy --manifest-path rust/Cargo.toml --locked --all-targets --all-features -- -D warnings
.\scripts\Publish-Rust.ps1
```

Paketleme betiği `artifacts` altında yeni bir klasöre `WinOpt-Setup.exe`, `WinOpt-Rust-win-x64.zip` ve her iki paketin SHA-256 doğrulama dosyalarını yazar. ZIP’in tamamını çıkarın ve `winopt.exe` dosyasını açın. Yanındaki komut satırı programını, katalogları ve lisansları aynı klasörde tutun.

</details>

[Geçiş kararları](rust/DECISIONS.md) · [Bilinen farklar ve açık kontroller](rust/MAP.md#bilinen-farklar-ve-açık-kontroller)
