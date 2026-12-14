# <img src="src/WinOpt.App/Assets/WinOpt.png" width="40" alt=""> WinOpt

Windows için Türkçe, taşınabilir sistem izleme ve ayar aracı. Bilgisayarınızın performansını ölçün, değişiklikleri önceden inceleyin ve desteklenen ayarları geri alın.

**Rust geliştirme sürümü** · [Derleme, komutlar ve bilinen farklar](rust/MAP.md). Bu kopyadaki `winopt.cmd` Rust sürümünü açar. Aşağıdaki indirme bağlantısı, ekran görüntüsü ve kullanım bilgileri yayımlanan 1.0.3 sürümüne aittir.

[**Windows x64 için indir**](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-win-x64.zip) · [Sürüm notları](https://github.com/Shidori5417/WinOpt/releases/latest) · [Kullanım rehberi](docs/KULLANIM.md) · [Derleme ve testler](https://github.com/Shidori5417/WinOpt/actions/workflows/ci.yml)

![WinOpt 1.0 genel bakış ekranında canlı grafikler, sekiz hızlı erişim düğmesi ve ayarların durumu](docs/genel-bakis-100.jpg)

## İlk kullanım

1. ZIP dosyasının **tamamını** kalıcı bir klasöre çıkarın ve `WinOpt.exe` dosyasını açın. Pakete .NET dahildir.
2. **Bilgisayarımı analiz et** ile önerileri inceleyin. İlk değişiklikten önce **Kurtarma merkezi** üzerinden desteklenen ayarları yedekleyin.
3. **Ctrl+K** ile bir sayfa veya ayar arayın. Sık kullandığınız araçları başlık çubuğundaki yıldızla favorilere ekleyin.

İlk normal açılışta WinOpt klasörü kullanıcı PATH’ine eklenir. Yeni bir terminalde veya **Win + R** penceresinde `winopt` yazabilirsiniz.

Birden fazla kopyanız varsa kullanmak istediğiniz klasörden `WinOpt.exe` dosyasını açın. **Görünüm ve sürüm → winopt komutuyla bu kopyayı aç** seçeneğini işaretleyin. Komutun kaydını kaldırmak için aynı kopyada işareti kaldırın.

## Hangi araçla başlamalı?

| Amacınız | WinOpt’ta açın |
| --- | --- |
| Bilgisayarın neden yavaşladığını incelemek | **Canlı izleme** ve **Ölçüm merkezi** ile işlemci, bellek ve GPU kullanımını karşılaştırın. |
| Çökme ve donmaları araştırmak | **Sistem sağlığı** ile son 24 saat, 7 gün veya 30 gündeki Windows olaylarını inceleyin. |
| Bir oyun ayarının etkisini görmek | **Oyun kütüphanesi** ile profil seçin. **Oyun ölçümü** ile FPS ve kare sürelerini karşılaştırın. |
| Bağlantı sorunlarını incelemek | **Bağlantı kalitesi** ile gecikme ve paket kaybını ölçün. **DNS ve ağ testi** ile önceki sonuçlara bakın. |
| Diskte yer açmak | **Disk analizi** ile büyük klasörleri ve kopyaları bulun. **Depolama** ile geçici dosyaları önizleyin. |
| Windows’u düzenlemek | **Profiller**, **Başlangıç**, **Servisler** ve **Uygulamalar** üzerinden tercihlerinizi yönetin. |

<details>
<summary>Canlı izleme ekranını göster</summary>

![İşlemci, bellek ve ekran kartı kullanımını gösteren WinOpt 1.0 grafikleri](docs/canli-izleme-100.jpg)

</details>

> [!IMPORTANT]
> **Geri Al** desteklenen ayarları eski değerlerine döndürür. Kalıcı olarak silinen dosyaları, kaldırılan uygulama verilerini veya Windows onarımlarını geri getirmez.

WinOpt.exe dijital olarak imzalanmamıştır. ZIP dosyasını doğrulamak için PowerShell üzerinden `Get-FileHash .\WinOpt-win-x64.zip` çalıştırıp sonucu [yayımlanan SHA-256 değeriyle](https://github.com/Shidori5417/WinOpt/releases/latest/download/WinOpt-win-x64.zip.sha256) karşılaştırın.

## Güncelleme

**Görünüm ve sürüm → Güncellemeleri denetle** ile yeni paketi ayrı bir klasöre indirebilirsiniz. WinOpt SHA-256 değerini doğrular. Otomatik indirme varsayılan olarak kapalıdır.

0.3.1 kullanıyorsanız uygulama içinden yükseltmek için GitHub CLI oturumu gerekir. Yukarıdaki ZIP’i yeni bir klasöre çıkararak da 1.0’a geçebilirsiniz. 1.0’da güncelleme için GitHub hesabı gerekmez.

<details>
<summary>Kaynak koddan çalıştırma</summary>

Windows x64 ve .NET 10 SDK ile proje kökünde çalıştırın.

```powershell
dotnet build WinOpt.slnx -c Release
dotnet test tests/WinOpt.Core.Tests -c Release --no-build
dotnet run --project src/WinOpt.App -c Release
```

[Komut satırı örnekleri ve paketleme](docs/KULLANIM.md#geliştirme)

</details>
