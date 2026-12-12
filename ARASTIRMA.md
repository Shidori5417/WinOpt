# Windows Optimizasyon Aracı: Araştırma Özeti (2026-12-12)

Bu özet 3 araştırma ajanının (Sonnet) raporlarından derlendi. [D] doğrulanmış kaynak, [T] topluluk iddiası, [?] doğrulanmamış.

## 1. Chris Titus Tech: WinUtil

- **Genel:** MIT lisanslı, yaklaşık 67.6k yıldız. `irm christitus.com/win | iex` ile çalışır. Sürüm şeması YY.MM.DD, yaklaşık 3 haftada bir çıkar; son görülen 26.11.13.
- **Teknoloji:** PowerShell + WPF (XAML). `Compile.ps1` her şeyi tek bir `winutil.ps1` dosyasında birleştirir.
- **Veri odaklı yapı:** `config/applications.json`, `tweaks.json` (yaklaşık 69 kayıt), `feature.json`, `preset.json`, `dns.json`.
- **Tweak şeması:** `registry[]` (Path/Name/Type/Value/OriginalValue), `service[]`, `InvokeScript`, `UndoScript`, `category`, `panel`, `Type` (Toggle/Combobox/Button).
- **Sekmeler:**
  - Install: winget/choco ile uygulama kurulumu.
  - Tweaks: Essential, Advanced/CAUTION ve Customize toggle'ları.
  - Config: Windows özellikleri ve onarımlar (WU reset, ağ reset, DISM/SFC).
  - Updates: Default / Security / Disabled.
  - Win11 Creator: özel ISO oluşturucu, eski adı MicroWin.
- **Presetler:** Minimal, Standard, Advanced. Ayrıca `-Preset` ve `-Config file.json` ile otomasyon.
- **Sorunlar:**
  - AV false positive.
  - `irm|iex` güven sorunu.
  - Windows güncellemeleri tweak'leri bozuyor (ör. KB5089573 sonrası Start revert çalışmıyor).
  - Win11 Creator Windows Update'i bozmuş.
  - Chocolatey kullanıcıya sormadan kuruluyor.
  - IPv6 kapatma eleştiriliyor.
  - MSIX PowerShell 7 ile DISM bozuluyor.
- **En çok istenenler:**
  - **Yerelleştirme (en çok istenen).**
  - Sessiz/CLI modu.
  - Tüm kullanıcılara uygulama.
  - Daha fazla tweak.
  - Sürücü yedekleme.
- Ayrıca Rust ile yazılmış Linux sürümü linutil var. Ücretli bir ".NET sürüm" de satıyor [?].

## 2. Rakipler

| Araç | Tür / Stack | Öne çıkan | Zayıf |
|---|---|---|---|
| Win11Debloat (Raphire, 65k yıldız) | PowerShell konsol menüsü | CLI/Sysprep, registry yedeği | GUI yok |
| Sophia Script (farag2) | PowerShell modülü, 150+ fonksiyon | Her tweak'in restore fonksiyonu var; SophiApp 2.0 WinUI 3 ile yazılıyor | Satır yorumlayarak seçim yapılıyor, teknik |
| O&O ShutUp10++ | Kapalı kaynak GUI | 3 seviyeli öneri etiketi, ayar başına undo | Kapalı kaynak, uygulama kaldırmıyor |
| privacy.sexy | Electron/TS, YAML | Çalıştırmadan önce kodu gösterir | Yavaşlamış, seçim zahmetli |
| Optimizer (hellzerg) | C# WinForms | 24+ dil | Arşivlendi [?] |
| Winhance | C# WinUI 3 + PS | ISO, autounattend, winget | Kaynağı açık ama lisansı OSI değil, undo belirsiz |
| **RyTuneX** | WinUI 3, AGPL | **4 risk rozeti, öğe başına geri alma, canlı durum tespiti, Türkçe** | En yakın rakip |
| Atlas OS / ReviOS | Playbook + AME Wizard | Güçlü oyun odağı | Güvenliği zayıflatıyor, Store/Game Pass bozuluyor |
| Tiny11 builder | ISO oluşturucu | Recipe sistemi | Geri alınamaz |
| Talon | Python wrapper | Basitlik | Defender exclusion C:\ istiyor, undo yok |
| ExplorerPatcher / Windhawk | Shell hook / mod motoru | Arayüz modları | Windows build değişiminde bozulur |
| BCU / BleachBit | Uninstaller / temizlik | Önizle, sonra sil | Ayrı kategori |

Diğer yaratıcılar:
- FR33THY: oyun tweak'leri, kanıtsız.
- valleyofdoom PC-Tuning: "her tweak'i benchmark et" yaklaşımı.

### Boşluklar (kimsenin iyi yapmadığı)

1. Somut sonuç etiketleri yok ("Store'u bozar", "güvenlik güncellemesini engeller").
2. Gerçek undo eksik: her ayarın "önceki değer" snapshot'ı tutulmuyor.
3. Kullanım profilleri yok (oyun, gizlilik, laptop pil, iş).
4. Tweak'in uygulandığı doğrulanmıyor, güncelleme sonrası drift tespiti ve yeniden uygulama yok.
5. Önce/sonra ölçüm yok (boot süresi, idle RAM, süreç sayısı, frame time).
6. Her tweak'te açıklama, kaynak ve "test edilen build" bilgisi yok.
7. İmzalı, şeffaf dağıtım eksik (`irm|iex` ve Defender exclusion yerine).

## 3. Teknik Gerçekler

### İşe yarayanlar

- Başlangıç uygulamalarını ve arka plan yükünü azaltmak.
- VBS/HVCI kapatma: yaklaşık %5-10 FPS kazancı, ama güvenlik bedeli var [D].
- Masaüstünde güç planı.
- HAGS ve Game Mode etkisi nötr; A/B toggle olarak sunulmalı [D].

### Placebo veya zararlı olanlar

- Timer resolution, core parking.
- Nagle/TcpAckFrequency, NetworkThrottlingIndex.
- BCDEdit tweak'leri.
- Registry temizleyici.
- Pagefile kapatma.
- Agresif servis kapatma.
- SysMain/Search kapatma.
- Defender kapatma.

### Gizlilik

- Home/Pro sürümlerinde telemetri tamamen kapanmaz; "Required" seviyesine iner [D]. Arayüz "minimum" demeli.
- Resmi yollar:
  - Copilot kaldırma GPO'su (Nisan 2026).
  - 25H2'de inbox app kaldırma politikası.
  - Policy anahtarları güncellemelerden daha iyi sağ çıkar.

### Korunması gerekenler

- Secure Boot, TPM: Valorant, FACEIT, BF6 ve BO7 için gerekli.
- WU/BITS/DoSvc.
- Store servisleri: ClipSVC, InstallService.
- Xbox servisleri.
- Hello (Ngc*).
- Spooler.

### Mühendislik

- **Stack önerisi:** C# .NET 8/9 + WPF (Fluent tema) veya WinUI 3. Tweak motoru ayrı bir kütüphane olmalı ve CLI ile de çalışabilmeli.
- **Her tweak üç metot uygular:** `Detect()` gerçek durumu okur, `Apply()`, `Revert()`. Önceki değer JSON journal'a yazılır.
- **API kullanımı:** registry, servis ve görevler için `reg.exe` yerine API kullanılmalı. Bu AV tetiklenmesini de azaltır.
- **AppX:** hem `Remove-AppxPackage` hem `Remove-AppxProvisionedPackage` gerekir.
- **Restore point:** `SystemRestorePointCreationFrequency` geçici olarak 0 yapılır, nokta oluşturulur, değer eski haline getirilir. Önce System Protection açık mı kontrol edilmeli.
- **İmzalama:** Azure Artifact Signing şahıslara yalnızca ABD/Kanada'da açık. Türkiye için OV sertifika gerekir (yıllık $150-300). SmartScreen itibarı zamanla oluşur.
- **Dağıtım:** winget manifest + Inno/MSI + portable. Güncelleme için Velopack.
- **Kaçınılacaklar:** Defender kapatma, sürücü paketleme, gereksinim atlatma (PUA olarak işaretlenir).
