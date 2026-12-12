# <img src="src/WinOpt.App/Assets/WinOpt.png" width="40" alt=""> WinOpt

**Windows için Türkçe sistem izleme ve ayar aracı.** Bilgisayarınızın durumunu görün, değiştirmek istediğiniz ayarları seçin ve uygulamadan önce etkilerini inceleyin.

[**Windows x64 için indir**](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-win-x64.zip) · [Sürüm notları](https://github.com/Shidori5417/WinOpt/releases/latest) · [Kullanım rehberi](docs/KULLANIM.md) · [Derleme ve testler](https://github.com/Shidori5417/WinOpt/actions/workflows/ci.yml)

![WinOpt 0.5.0 geliştirme sürümü, canlı işlemci ve bellek grafikleri ile ayar kartları](docs/genel-bakis-050.jpg)

*Görüntü 0.5.0 geliştirme sürümünden alınmıştır. İndirme bağlantısı GitHub’da yayımlanmış son paketi açar.*

## Hızlı başlangıç

1. [Windows x64 paketini indirin](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-win-x64.zip).
2. Arşivin **tamamını** bir klasöre çıkarın ve `WinOpt.exe` dosyasını açın. Kurulum gerekmez.
3. **Genel bakış** ekranından başlayın. İlk değişiklikten önce **Kurtarma merkezi** üzerinden desteklenen ayarları yedekleyin.

## Komutla açma

ZIP’i kalıcı bir klasöre çıkarın. İlk normal açılışta WinOpt klasörü kullanıcı PATH’ine eklenir. Yeni bir terminalde veya **Win + R** penceresinde `winopt` yazın. Kaydı **Görünüm ve sürüm** bölümünden kaldırabilirsiniz.

## Kaynak kodundaki yenilikler

- **0.9.0** ile **Sistem → Sistem sağlığı** ekranında son 24 saat, 7 gün veya 30 gündeki hataları inceleyin. Tekrarlanan uygulama çökmelerini görün, WinOpt’un kararlılık tahminini ve önerilen kontrolleri değerlendirin.

- **0.8.0** ile **Depolama ve bakım → Disk analizi** ekranında hangi klasörlerin yer kapladığını haritada görün. Büyük dosyaları filtreleyin ve aynı içerikli kopyaları karşılaştırın. **Depolama** ekranı eski geçici dosyaları incelemeniz için önerir.

- **0.7.0** ile **Ağ ve bağlantı → Bağlantı kalitesi** ekranında yerel ağ ve internet gecikmesini birlikte ölçün. Canlı grafiklerde indirme ve yükleme hızlarını izleyin, son 20 DNS testini karşılaştırın.

- **0.6.0** ile **Optimizasyon → Oyun kütüphanesi** üzerinden yerel oyunları bulun ve her oyun için bir profil kaydedin. **Oyun ölçümü** ekranında son 30 ölçümü inceleyin, aynı uygulamanın sonuçlarını karşılaştırın ve raporu metin dosyasına aktarın.

- **0.5.0** ana sayfasında işlemci ve bellek kullanımını canlı izleyin. Başlık çubuğundaki yıldızla sayfaları favorilere ekleyin. Son dört sayfa yalnızca geçerli oturumda gösterilir.

- **0.4.0** için Genel bakış → **Bilgisayarımı analiz et** ile kullanım amacınıza göre henüz uygulanmamış ayarları inceleyin. Başlangıç kayıtlarını ve iki saniyelik süreç örneğini görün. Yalnızca seçip onayladığınız ayarlar uygulanır.
- **0.3.2** ile güncelleme denetimi GitHub CLI gerektirmez. Uygulama içinden yükselttikten sonra önceki sürümü tekrar indirebilirsiniz.

## 0.3 sürümünde yeni

- **Oyun analizi** desteklenen Intel sürücülerinden Resizable BAR durumunu okur.
- **Ölçüm merkezi** GPU ve sistemdeki ısıl sınırları gösterir. Bufferbloat testi indirme ve yükleme sırasındaki gecikmeyi karşılaştırır.
- **Sürücüler** Windows Update tekliflerini tarar. Seçili sürücü onayınızla indirilir ve kurulur.

## Temel özellikler

- **Ölçüm merkezi** ile aynı iş yükünü değişiklikten önce ve sonra ölçün. CPU, bellek, SSD, açılış, ağ ve uyku raporlarını inceleyin.
- **Profiller** bölümünde amacınıza ve donanımınıza göre öneri alın.
- **Oyun ölçümü** bölümünde tek oturumluk otomatik profil seçin. WinOpt açık kaldığı sürece oyunu takip eder ve çıkışta değişiklikleri geri almayı dener.

## Neler yapabilirsiniz?

| Amaç | Araçlar |
| --- | --- |
| Sistemi tanıyın | Donanım bilgileri, canlı CPU, RAM ve GPU grafikleri, sistem sağlığı |
| Performansı karşılaştırın | FPS ve kare süresi ölçümleri, oyun ayarları, güç planları |
| Windows’u düzenleyin | Hazır ve özel profiller, gizlilik, kişiselleştirme, başlangıç ve servisler |
| Yer açın | Klasör boyutları, yinelenen dosyalar, önbellek temizliği, uygulama kaldırma |
| Bağlantıyı inceleyin | DNS testi, gecikme, paket kaybı ve ağ trafiği |
| Bakım yapın | Güvenlik durumu, Windows onarımı, sürücü yedekleme ve geri yükleme noktaları |

> [!IMPORTANT]
> **Geri Al** yalnızca desteklenen ayar değişikliklerini kapsar. Kalıcı olarak silinen dosyaları ve kaldırılan uygulamaların verilerini kurtarmaz.

## Güncellemeler

**Görünüm ve sürüm** bölümünde otomatik indirmeyi açabilirsiniz. Bu seçenek varsayılan olarak kapalıdır. 0.3.1 paketinde GitHub CLI oturumu gerekir. 0.3.2 ve sonrasında GitHub hesabı gerekmez. Yeni sürüm ayrı klasöre çıkarılır.

<details>
<summary>Kaynak koddan çalıştırma</summary>

Windows x64 ve .NET 10 SDK ile proje kökünde çalıştırın.

```powershell
dotnet build WinOpt.slnx
dotnet test tests/WinOpt.Core.Tests --no-build
dotnet run --project src/WinOpt.App
```

[Komut satırı örnekleri ve paketleme](docs/KULLANIM.md#geliştirme)

</details>
