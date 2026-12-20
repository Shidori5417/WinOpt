# WinOpt 2.0 · Windows x64 dağıtımı

GitHub sürümü iki biçimde sunulur. Kurulum paketi kullanıcıya ait Başlat kısayolunu ve `winopt` komutunu yönetir. Taşınabilir ZIP’i kullanmak için içeriğini aynı klasöre çıkarın. Microsoft Store gönderimi yapılmadı.

## Dosyaları kontrol etme

GitHub sürüm sayfasından indirdiğiniz dosyaların özetlerini sayfadaki SHA-256 değerleriyle karşılaştırın. Aynı sürümün kurulum dosyasını ve ZIP’ini indirdiyseniz PowerShell’de aşağıdaki komutları çalıştırabilirsiniz.

```powershell
Get-FileHash .\WinOpt-Setup.exe, .\WinOpt-Rust-win-x64.zip -Algorithm SHA256
$probe = Start-Process .\WinOpt-Setup.exe -ArgumentList '--verify-against', 'WinOpt-Rust-win-x64.zip' -Wait -PassThru -WindowStyle Hidden
$probe.ExitCode
```

2.0 ve sonrasında bu komut ZIP’i gömülü arşivle bayt bayt karşılaştırır ve içeriği geçici bir klasörde doğrular. PATH’i ve Başlat kısayolunu değiştirmez. Çıkış kodu 0 başarı, 1 dosya veya doğrulama hatası, 2 geçersiz komut demektir. Yalnızca gömülü paketi sınamak için `--verify` kullanın. Karşılaştırma yayıncı kimliğini doğrulamaz.

## Veriler ve izinler

- Analiz ve önizleme ayrı adımlardır. Ayarları değiştirmek için onay gerekir. Bazı işlemler yönetici izni ister. Silinen dosyaları ve kaldırılan uygulamaları WinOpt geri alma kaydıyla kurtaramazsınız.
- Tercihler ve tanı günlükleri `%LOCALAPPDATA%\WinOpt\Rust` altında tutulur. Oturum kaydı sayfa ve olay bilgisi içerir. Hata günlüklerini ve dışa aktarılan raporları paylaşmadan önce inceleyin.
- GitHub güncellemeleri, WinGet sorguları, Windows Update sürücü taraması, DNS ve bağlantı testleri internet erişimi kullanabilir. DNS testi seçili sunuculara alan adı sorguları gönderir. İlk canlı kare süresi ölçümü PresentMon indirebilir.
- Güncelleme sonrası **Ayarlar ve sürüm → Durumu göster** ile çalışan klasörü kontrol edin. Önceki sürüm kaydı varsa geri dönüş seçeneğini inceleyin. Sürüm değiştirmek sistem ayarlarını geri almaz.

## Store dağıtımından önce açık kontroller

- Yayıncı kimliği ve imza sürecini doğrulayın. İmzalanmış dosyalar için paketleri ve özetleri yeniden üretin.
- Temiz bir Windows sanal makinesinde standart kullanıcı kurulumu, çevrimdışı açılış, eski sürümden yükseltme, geri dönüş ve kaldırmayı sınayın. PATH ve kısayollarda kalan kayıtları kontrol edin.
- Store dağıtımında güncelleme yöntemini, yönetici izni gerektiren eylemleri ve isteğe bağlı donanım bileşenlerini ayrı değerlendirin.
- Ekran okuyucu, yüksek karşıtlık, UAC iptali ve farklı GPU sürücülerinde canlı oturum testlerini tamamlayın.
