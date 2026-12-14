# WinOpt • Rust geliştirme sürümü

Arayüz ve komut satırı ayrı Rust programlarıdır. `winopt.exe` yerel Win32 ekranlarını açar. `winopt-cli.exe` işlemleri yürütür. İkisini aynı klasörde tutun. C# uygulaması ve .NET 10 çalışma zamanı bu pakete dahil edilmez. Bazı Windows sorguları ve ayarları sistemdeki Windows PowerShell, CIM ve Windows komutlarını kullanır. Uygulama kurulumu için WinGet gerekir.

## Windows x64 üzerinde derleme

Kararlı Rust ve Windows derleme araçlarını kullanın. MSVC hedefi için Visual Studio C++ araçları, GNU hedefi için MinGW-w64 binutils (`as.exe` ve `dlltool.exe`) PATH üzerinde bulunmalıdır. Depo kökünde çalıştırın.

```powershell
cargo build --manifest-path rust/Cargo.toml --locked --bins
cargo test --manifest-path rust/Cargo.toml --locked
cargo clippy --manifest-path rust/Cargo.toml --locked --all-targets -- -D warnings
.\scripts\Publish-Rust.ps1
```

Paketleme betiği iki programı, katalogları, simgeyi, komut dosyasını ve PawnIO modülünün lisansı ile kaynak kodunu yeni bir klasöre yazar. ZIP ve SHA-256 dosyaları `artifacts` altında oluşturulur. Yerel başlatıcı önce Release, ardından Debug derlemesini seçer.

## İlk kullanım

```powershell
.\winopt.cmd
.\winopt.cmd help
.\winopt.cmd validate
.\winopt.cmd list --catalog gaming
.\winopt.cmd apply --only gaming.mode.on --dry-run
.\winopt.cmd journals
.\winopt.cmd revert --journal "C:\ProgramData\WinOpt\journals\örnek.json" --dry-run
```

Katalog ekranlarında açılır listeden kimlik seçin. Birden fazla kimliği virgülle ayırabilirsiniz. Önizleme sonrası uygulamayı ayrıca onaylayın. Yalnızca güvendiğiniz katalog ve geri alma kayıtlarını kullanın. Disk temizliği ile paket kaldırma işlemleri geri alma günlüğüne dahil değildir.

## Kapsam

| Alan | Rust sürümündeki durum |
| --- | --- |
| Arayüz | Win32, Türkçe ekranlar, arka planda çalışan komutlar, son 60 ölçümün grafikleri |
| Ayarlar | Altı JSON kataloğu, denetim, önizleme, uygulama, geri alma, kullanıcı ayarı yedekleri ve sekiz profil |
| Sistem | Donanım, CPU ve RAM, GPU yükü, sürücüler, pil, ağ trafiği, güncellemeler, sağlık ve güvenlik raporları |
| Yönetim | Başlangıç, izin verilen servisler, WinGet uygulamaları, Debloat profilleri ve geçmiş |
| Depolama | Geçici dosyalar, büyük dosyalar, kopya tespiti ve temizlik geçmişi |
| Ağ ve oyun | DNS ölçümü, bağlantı kalitesi, oyun keşfi, GPU tercihi ve PresentMon CSV analizi |
| Kayıtlar | 1.0.3 biçimindeki etkin JSON kayıtları ve tamamlanmış girdiler ayrı tutulur. Geri alma öncesinde mevcut değer tekrar denetlenir. |

## Bilinen farklar ve açık kontroller

- [Geçiş kararları](DECISIONS.md) uyarınca eski arayüz ve metin biçimi değişebilir. C# kaynakları ve testleri davranış karşılaştırması için depoda duruyor.
- WinUI sürümündeki otomatik uygulama güncellemesi, arama ve favoriler, canlı PresentMon kaydı, oyun oturumu otomasyonu, gelişmiş raporların ve önerilerin tümü henüz taşınmadı. Kullanıcı PATH kaydı bu geliştirme paketinde **Sürüm ve komut** ekranından isteğe bağlı yapılır.
- Sensörlerde WMI ve GPU sürücüsü kullanılır. Doğrudan CPU paket sıcaklığı yalnızca desteklenen Intel Alder Lake masaüstü işlemcilerde, doğrulanan PawnIO 2.2.0 kitaplığıyla denenir. Sürücü kurulmaz. Yönetici izni gerekebilir. Diğer işlemcilerde LibreHardwareMonitor veya OpenHardwareMonitor WMI verisi gerekir.
- Tüm eylemlerin Windows üzerindeki gerçek uygulama ve geri alma döngüleri, yönetici izni gerektiren ölçümler ve farklı donanımlar hâlâ sınanmalıdır. Tam eşdeğerlik onayı verilmedi. Eski sürümün yerini kendiliğinden almaz.
