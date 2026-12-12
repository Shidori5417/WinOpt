# WinOpt

Windows ayarlarını incelemek, seçili değişiklikleri uygulamak ve geri almak için Türkçe WinUI 3 arayüzü ve komut satırı aracı.

## Özellikler

- Gizlilik, ağ ve kişiselleştirme ayarlarının mevcut durumunu gösterir.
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

`audit` mevcut ayarları okur. Değişiklik yapmadan önce `apply --dry-run` ile planı inceleyin. Bazı işlemler yönetici yetkisi gerektirir. Geri alma kayıtları ayar değişikliklerini kapsar. Uygulama kurulumları ve güncellemeleri ayrı yönetilir.
