<#
.SYNOPSIS
  Gizlilik sertlestirme (prototip, WinOpt.Core motorunu kullanir).
  Her degisiklikten once mevcut deger journal'a yazilir, uygulanir, dogrulanir; journal ile birebir geri alinir.
  Windows Defender'a DOKUNMAZ.

.KULLANIM (Yonetici PowerShell, kendi hesabinizla):
  .\Gizlilik-Sertlestir.ps1 -Mode Audit                     # durum raporu + telemetri gonderim kaniti
  .\Gizlilik-Sertlestir.ps1 -Mode Apply                     # uygula (geri yukleme noktasi + journal)
  .\Gizlilik-Sertlestir.ps1 -Mode Apply -IncludeOptional    # + uygulama izinleri, Phone Link/cihazlar arasi
  .\Gizlilik-Sertlestir.ps1 -Mode Revert                    # son gizlilik journal'ini geri al
  .\Gizlilik-Sertlestir.ps1 -Mode Revert -Journal "C:\ProgramData\WinOpt\gizlilik-journal-....json"
#>
[CmdletBinding()]
param(
  [ValidateSet('Audit','Apply','Revert')] [string]$Mode = 'Audit',
  [switch]$IncludeOptional,
  [switch]$NoRestorePoint,
  [string]$Journal
)
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'WinOpt.Core.psm1') -Force -DisableNameChecking

if ($Mode -ne 'Audit' -and -not (Test-WinOptAdmin)) {
  Write-Host 'Bu mod yonetici yetkisi ister. PowerShell''i "Yonetici olarak calistir" ile acin.' -ForegroundColor Red
  exit 1
}

# ---------------------------------------------------------------- katalog
# Type: Reg | Task | TaskFolder | Service   (alanlar icin WinOpt.Core.psm1 basligina bakin)
$Items = @(
  # --- Zamanlanmis gorevler (telemetri / geri bildirim / pazarlama)
  @{ Id='task.sustainability'; Cat='Telemetri'; Desc='SustainabilityTelemetry gorevi'; Type='Task'; TaskPath='\Microsoft\Windows\Sustainability\'; TaskName='SustainabilityTelemetry' }
  @{ Id='task.feedbacktoast';  Cat='Telemetri'; Desc='PerformanceTrace geri bildirim bildirimi'; Type='Task'; TaskPath='\Microsoft\Windows\PerformanceTrace\'; TaskName='ShowFeedbackToast' }
  @{ Id='task.powereff';       Cat='Telemetri'; Desc='Power Efficiency Diagnostics (enerji raporu toplama)'; Type='Task'; TaskPath='\Microsoft\Windows\Power Efficiency Diagnostics\'; TaskName='AnalyzeSystem' }
  @{ Id='task.mapstoast';      Cat='Telemetri'; Desc='Haritalar bildirim gorevi'; Type='Task'; TaskPath='\Microsoft\Windows\Maps\'; TaskName='MapsToastTask' }
  @{ Id='task.softlanding';    Cat='Reklam/Oneri'; Desc='SoftLanding (ipucu/pazarlama icerigi) gorevleri'; Type='TaskFolder'; Folder='\SoftLanding\' }

  # --- Servisler
  @{ Id='svc.inventory'; Cat='Telemetri'; Desc='InventorySvc (uygulama envanteri / uyumluluk degerlendirme) -> Devre disi'; Type='Service'; Name='InventorySvc'; Start='disabled' }
  @{ Id='svc.pca';       Cat='Telemetri'; Desc='PcaSvc (Program Uyumluluk Yardimcisi) -> El ile'; Type='Service'; Name='PcaSvc'; Start='demand' }

  # --- Delivery Optimization: servisi kapatmak yerine P2P'yi kapat (WU/Store bozulmaz)
  @{ Id='pol.do.mode'; Cat='Ag'; Desc='Delivery Optimization P2P kapali (sadece HTTP, DODownloadMode=0)'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization'; Name='DODownloadMode'; Value=0; Kind='DWord' }

  # --- Copilot / AI / bulut icerik policy
  @{ Id='pol.copilot.hklm'; Cat='AI'; Desc='Windows Copilot kapali (makine policy)'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot'; Name='TurnOffWindowsCopilot'; Value=1; Kind='DWord' }
  @{ Id='pol.copilot.hkcu'; Cat='AI'; Desc='Windows Copilot kapali (kullanici policy)'; Type='Reg'; Path='HKCU:\Software\Policies\Microsoft\Windows\WindowsCopilot'; Name='TurnOffWindowsCopilot'; Value=1; Kind='DWord' }
  @{ Id='pol.ai.hkcu';      Cat='AI'; Desc='AI veri analizi (Recall) kapali - kullanici'; Type='Reg'; Path='HKCU:\Software\Policies\Microsoft\Windows\WindowsAI'; Name='DisableAIDataAnalysis'; Value=1; Kind='DWord' }
  @{ Id='pol.cc.tailored';  Cat='Telemetri'; Desc='Tani verisiyle kisisellestirilmis deneyim kapali (policy)'; Type='Reg'; Path='HKCU:\Software\Policies\Microsoft\Windows\CloudContent'; Name='DisableTailoredExperiencesWithDiagnosticData'; Value=1; Kind='DWord' }
  @{ Id='pol.cc.softland';  Cat='Reklam/Oneri'; Desc='Windows ipuclari (SoftLanding) kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent'; Name='DisableSoftLanding'; Value=1; Kind='DWord' }
  @{ Id='pol.cc.cloudopt';  Cat='Reklam/Oneri'; Desc='Bulut optimize icerik (onerilen uygulamalar vb.) kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Windows\CloudContent'; Name='DisableCloudOptimizedContent'; Value=1; Kind='DWord' }
  @{ Id='pol.searchsugg';   Cat='Arama'; Desc='Arama kutusunda web/Bing onerileri kapali'; Type='Reg'; Path='HKCU:\Software\Policies\Microsoft\Windows\Explorer'; Name='DisableSearchBoxSuggestions'; Value=1; Kind='DWord' }
  @{ Id='usr.bingsearch';   Cat='Arama'; Desc='Baslat aramasinda Bing kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\Search'; Name='BingSearchEnabled'; Value=0; Kind='DWord' }
  @{ Id='pol.widgets';      Cat='Reklam/Oneri'; Desc='Widgets / Haberler ve Ilgi Alanlari kapali (policy)'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Dsh'; Name='AllowNewsAndInterests'; Value=0; Kind='DWord' }
  @{ Id='pol.inputpers';    Cat='Yazma Verisi'; Desc='Giris kisisellestirme (yazma/murekkep ogrenme) kapali (policy)'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\InputPersonalization'; Name='AllowInputPersonalization'; Value=0; Kind='DWord' }

  # --- Yazma / murekkep verisi (kullanici)
  @{ Id='usr.ink.text';   Cat='Yazma Verisi'; Desc='Ortuk metin toplama kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\InputPersonalization'; Name='RestrictImplicitTextCollection'; Value=1; Kind='DWord' }
  @{ Id='usr.ink.ink';    Cat='Yazma Verisi'; Desc='Ortuk murekkep toplama kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\InputPersonalization'; Name='RestrictImplicitInkCollection'; Value=1; Kind='DWord' }
  @{ Id='usr.ink.contacts'; Cat='Yazma Verisi'; Desc='Kisi listesinin yazma modeline alinmasi kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\InputPersonalization\TrainedDataStore'; Name='HarvestContacts'; Value=0; Kind='DWord' }
  @{ Id='usr.speech';     Cat='Yazma Verisi'; Desc='Cevrimici konusma tanima kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy'; Name='HasAccepted'; Value=0; Kind='DWord' }
  @{ Id='usr.langlist';   Cat='Telemetri'; Desc='Web sitelerinin dil listesine erismesi kapali'; Type='Reg'; Path='HKCU:\Control Panel\International\User Profile'; Name='HttpAcceptLanguageOptOut'; Value=1; Kind='DWord' }
  @{ Id='usr.siuf';       Cat='Telemetri'; Desc='Geri bildirim isteme sikligi: asla'; Type='Reg'; Path='HKCU:\Software\Microsoft\Siuf\Rules'; Name='NumberOfSIUFInPeriod'; Value=0; Kind='DWord' }

  # --- Oneriler / reklamlar (ContentDeliveryManager)
  @{ Id='cdm.systempane';  Cat='Reklam/Oneri'; Desc='Ayarlar uygulamasinda onerilen icerik kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SystemPaneSuggestionsEnabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.tips';        Cat='Reklam/Oneri'; Desc='Windows kullanirken ipucu ve oneriler kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SubscribedContent-338389Enabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.settings1';   Cat='Reklam/Oneri'; Desc='Ayarlarda onerilen icerik (353694) kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SubscribedContent-353694Enabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.settings2';   Cat='Reklam/Oneri'; Desc='Ayarlarda onerilen icerik (353696) kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SubscribedContent-353696Enabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.welcome';     Cat='Reklam/Oneri'; Desc='Guncelleme sonrasi "Windows hos geldiniz" deneyimi kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SubscribedContent-310093Enabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.lockfacts';   Cat='Reklam/Oneri'; Desc='Kilit ekraninda eglenceli bilgiler/ipuclari kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='RotatingLockScreenOverlayEnabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.lockfacts2';  Cat='Reklam/Oneri'; Desc='Kilit ekrani ipucu icerigi (338387) kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SubscribedContent-338387Enabled'; Value=0; Kind='DWord' }
  @{ Id='cdm.softlanding'; Cat='Reklam/Oneri'; Desc='SoftLanding kullanici anahtari kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager'; Name='SoftLandingEnabled'; Value=0; Kind='DWord' }
  @{ Id='usr.scoobe';      Cat='Reklam/Oneri'; Desc='"Cihazinizi kurmayi bitirin" onerisi kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement'; Name='ScoobeSystemSettingEnabled'; Value=0; Kind='DWord' }
  @{ Id='usr.start.iris';  Cat='Reklam/Oneri'; Desc='Baslat: ipucu/uygulama tanitim onerileri kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'; Name='Start_IrisRecommendations'; Value=0; Kind='DWord' }
  @{ Id='usr.start.acct';  Cat='Reklam/Oneri'; Desc='Baslat: hesap bildirimleri kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'; Name='Start_AccountNotifications'; Value=0; Kind='DWord' }
  @{ Id='usr.syncprov';    Cat='Reklam/Oneri'; Desc='Gezginde senkron saglayici (OneDrive vb.) reklamlari kapali'; Type='Reg'; Path='HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'; Name='ShowSyncProviderNotifications'; Value=0; Kind='DWord' }

  # --- ISTEGE BAGLI: uygulama izinleri (kamera/mikrofon/belgeler bilerek DISARIDA)
  @{ Id='perm.appdiag';   Cat='Izinler'; Optional=$true; Desc='Uygulamalarin tani bilgisine erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\appDiagnostics'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.account';   Cat='Izinler'; Optional=$true; Desc='Hesap bilgisine erisim: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userAccountInformation'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.contacts';  Cat='Izinler'; Optional=$true; Desc='Kisiler erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\contacts'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.calendar';  Cat='Izinler'; Optional=$true; Desc='Takvim erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\appointments'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.phonecall'; Cat='Izinler'; Optional=$true; Desc='Telefon aramalari erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\phoneCall'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.email';     Cat='Izinler'; Optional=$true; Desc='E-posta erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\email'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.chat';      Cat='Izinler'; Optional=$true; Desc='Mesajlasma (SMS) erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\chat'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.tasks';     Cat='Izinler'; Optional=$true; Desc='Gorevler erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userDataTasks'; Name='Value'; Value='Deny'; Kind='String' }
  @{ Id='perm.activity';  Cat='Izinler'; Optional=$true; Desc='Hareket/etkinlik verisi erisimi: kapali'; Type='Reg'; Path='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\activity'; Name='Value'; Value='Deny'; Kind='String' }

  # --- ISTEGE BAGLI: Phone Link / cihazlar arasi devam (kullaniyorsaniz uygulamayin)
  @{ Id='svc.cdp';      Cat='Cihazlar Arasi'; Optional=$true; Desc='CDPSvc (Connected Devices Platform) -> El ile'; Type='Service'; Name='CDPSvc'; Start='demand' }
  @{ Id='pol.cdp';      Cat='Cihazlar Arasi'; Optional=$true; Desc='Cihazlar arasi deneyimler kapali (policy)'; Type='Reg'; Path='HKLM:\SOFTWARE\Policies\Microsoft\Windows\System'; Name='EnableCdp'; Value=0; Kind='DWord' }
)

if ($IncludeOptional) { $Selected = @($Items) } else { $Selected = @($Items | Where-Object { -not $_.Optional }) }

# ---------------------------------------------------------------- telemetri kaniti
function Show-TelemetryEvidence {
  $dt = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Diagnostics\DiagTrack' -ErrorAction SilentlyContinue
  $svc = Get-Service DiagTrack -ErrorAction SilentlyContinue
  $max = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection' -ErrorAction SilentlyContinue).MaxTelemetryAllowed
  Write-Host "`n--- Telemetri gonderim kaniti" -ForegroundColor Cyan
  if ($svc) { Write-Host ("DiagTrack servisi: {0} / {1}" -f $svc.Status, $svc.StartType) }
  if ($null -ne $max) { Write-Host "Windows'un uyguladigi azami seviye (MaxTelemetryAllowed): $max  (Home/Pro'da taban 1 = Required)" }
  if ($dt -and $dt.LastSuccessfulUploadTime) {
    $last = [DateTime]::FromFileTime($dt.LastSuccessfulUploadTime)
    Write-Host "Son basarili telemetri gonderimi: $last" -ForegroundColor Yellow
  }
  $ev = Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = 'Service Control Manager'; Id = 7040 } -MaxEvents 300 -ErrorAction SilentlyContinue |
        Where-Object { $_.Message -match 'DiagTrack|Connected User Experiences|Kullan.c. Deneyimleri' } | Select-Object -First 1
  if ($ev) { Write-Host "DiagTrack baslangic turu son degisikligi: $($ev.TimeCreated)" }
  if ($svc -and $svc.StartType -eq 'Disabled' -and $dt.LastSuccessfulUploadTime -and $ev -and [DateTime]::FromFileTime($dt.LastSuccessfulUploadTime) -lt $ev.TimeCreated) {
    Write-Host 'SONUC: Servis kapatildiktan sonra hic telemetri gonderilmemis.' -ForegroundColor Green
  } elseif ($svc -and $svc.StartType -ne 'Disabled') {
    Write-Host 'SONUC: DiagTrack calisabilir durumda; telemetri gonderimi devam ediyor olabilir.' -ForegroundColor Yellow
  }
}

# ---------------------------------------------------------------- calistir
switch ($Mode) {
  'Audit' {
    [void](Invoke-WinOptAudit $Selected)
    Show-TelemetryEvidence
    if (-not $IncludeOptional) { Write-Host "`nNot: istege bagli maddeler (izinler, cihazlar arasi) icin -IncludeOptional ekleyin." -ForegroundColor DarkGray }
  }
  'Apply' {
    [void](Invoke-WinOptApply -Items $Selected -Prefix 'gizlilik' -NoRestorePoint:$NoRestorePoint -RestorePointName 'Gizlilik sertlestirme oncesi')
    Update-ShellState
    Write-Host 'Bazi degisikliklerin tam etkisi icin oturumu kapatip acin veya yeniden baslatin.' -ForegroundColor DarkGray
  }
  'Revert' {
    # Eski surumun journal'lari (journal-*.json) ayni bicimde; -Journal verilmediyse onlara da bak
    if (-not $Journal -and -not (Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'gizlilik-journal-*.json' -ErrorAction SilentlyContinue)) {
      $legacy = Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'journal-*.json' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
      if ($legacy) { $Journal = $legacy.FullName }
    }
    [void](Invoke-WinOptRevert -Items $Items -Prefix 'gizlilik' -Journal $Journal)
    Update-ShellState
  }
}