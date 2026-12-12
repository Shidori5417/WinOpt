# WinOpt

Windows ayarlarını incelemek, seçili değişiklikleri uygulamak ve geri almak için Türkçe WinUI 3 arayüzü ve komut satırı aracı.

## Özellikler

- Gizlilik, ağ ve kişiselleştirme ayarlarının mevcut durumunu gösterir.
- Performans bölümünde pencere efektlerini ve klasik menülerin açılma süresini yönetir.
- Gaming bölümünde Oyun Modu ve Game Bar kaydını yönetir. Önceden kişiselleştirmede bulunan iki kayıt ayarı aynı kimliklerle Gaming bölümüne taşındı.
- Güç Yönetimi, cihazda bulunan standart planları ve etkin planın ekran ve uyku sürelerini gösterir. Pil seçenekleri yalnızca pil algılandığında kullanılabilir.
- Uygulama öncesinde değişiklikleri listeler ve geri alma kaydı tutar.
- WinGet üzerinden uygulama kurulumlarını ve güncellemelerini yönetir.
- DNS yanıt süresini, ping değerlerini ve paket kaybını ölçer.

## Geliştirme

Windows x64 ve .NET 10 SDK ile proje kökünde aşağıdaki komutları çalıştırın. İlk derleme NuGet paketlerini indirir.

```powershell
dotnet build WinOpt.slnx
dotnet test tests/WinOpt.Core.Tests --no-build
.\winopt.cmd validate
.\winopt.cmd audit
```

Arayüzü başlatmak için `dotnet run --project src/WinOpt.App` komutunu kullanın. Uygulama yönetimi için WinGet gerekir.

## Kullanım

Yeni modülleri incelemek ve bir değişikliği önizlemek için

```powershell
.\winopt.cmd audit --catalog performans,gaming,guc
.\winopt.cmd apply --catalog guc --only power.sleep.ac.30 --dry-run
```

Güç planını ve süreleri ayrı işlemlerde uygulayın. Süreler etkin plana kaydedilir. Geri alma, o sırada başka bir plan etkin olsa bile ilk planın sürelerini geri yükler.

`audit` mevcut ayarları okur. Değişiklik yapmadan önce `apply --dry-run` ile planı inceleyin. Bazı işlemler yönetici yetkisi gerektirir. Geri alma kayıtları ayar değişikliklerini kapsar. Uygulama kurulumları ve güncellemeleri ayrı yönetilir.
