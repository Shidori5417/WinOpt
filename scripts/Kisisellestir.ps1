<#
.SYNOPSIS
  Windows ayarlari / kisisellestirme (prototip). Secime dayali; journal ile birebir geri alinir.

.KULLANIM:
  .\Kisisellestir.ps1 -Mode List                                  # tum secenekler (grup adlari) ve varsayilanlar
  .\Kisisellestir.ps1 -Mode Audit                                 # her secenegin su anki durumu
  .\Kisisellestir.ps1 -Mode Apply                                 # sadece [V] isaretli varsayilanlari uygula
  .\Kisisellestir.ps1 -Mode Apply -Only numlock.on,theme.dark,explorer.classicmenu -RestartExplorer
  .\Kisisellestir.ps1 -Mode Revert                                # son kisisellestirme journal'ini geri al

  HKLM / acilis ekrani (NumLock, uzun yollar, Hizli Baslatma...) maddeleri Yonetici ister.
  Sadece HKCU maddelerini seciyorsaniz normal PowerShell yeterli.
#>
[CmdletBinding()]
param(
  [ValidateSet('List','Audit','Apply','Revert')] [string]$Mode = 'List',
  [string[]]$Only,
  [switch]$RestartExplorer,
  [switch]$NoRestorePoint,
  [string]$Journal
)
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'WinOpt.Core.psm1') -Force -DisableNameChecking

$ADV  = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$PERS = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$DEFKB = 'Registry::HKEY_USERS\.DEFAULT\Control Panel\Keyboard'

# New-Tw: kisa yardimci -> Reg maddesi
function New-Tw($Group, $Cat, $Desc, $Path, $Name, $Value, $Kind = 'DWord', $Refresh = 'none', [switch]$Default, $RemoveKey) {
  @{ Id = "$Group|$Path|$Name"; Group = $Group; Cat = $Cat; Desc = $Desc; Type = 'Reg'; Path = $Path; Name = $Name; Value = $Value; Kind = $Kind; Refresh = $Refresh; Default = [bool]$Default; RemoveKeyOnRevert = $RemoveKey }
}

$Items = @(
  # --- Klavye / fare
  (New-Tw 'numlock.on'  'Klavye' 'NumLock acilista ACIK (giris ekrani, Hizli Baslatma uyumlu)' $DEFKB 'InitialKeyboardIndicators' '2147483650' 'String' 'reboot' -Default)
  (New-Tw 'numlock.on'  'Klavye' 'NumLock acilista ACIK (kullanici oturumu)' 'HKCU:\Control Panel\Keyboard' 'InitialKeyboardIndicators' '2' 'String' 'signout' -Default)
  (New-Tw 'numlock.off' 'Klavye' 'NumLock acilista KAPALI (giris ekrani)' $DEFKB 'InitialKeyboardIndicators' '2147483648' 'String' 'reboot')
  (New-Tw 'numlock.off' 'Klavye' 'NumLock acilista KAPALI (kullanici oturumu)' 'HKCU:\Control Panel\Keyboard' 'InitialKeyboardIndicators' '0' 'String' 'signout')
  (New-Tw 'input.mouseaccel.off' 'Fare' 'Fare ivmesi (Isaretci hassasligini artir) kapali' 'HKCU:\Control Panel\Mouse' 'MouseSpeed' '0' 'String' 'mouse' -Default)
  (New-Tw 'input.mouseaccel.off' 'Fare' 'Fare ivmesi esik 1' 'HKCU:\Control Panel\Mouse' 'MouseThreshold1' '0' 'String' 'mouse' -Default)
  (New-Tw 'input.mouseaccel.off' 'Fare' 'Fare ivmesi esik 2' 'HKCU:\Control Panel\Mouse' 'MouseThreshold2' '0' 'String' 'mouse' -Default)
  (New-Tw 'input.stickykeys.off' 'Klavye' 'Yapiskan Tuslar kisayolu (5x Shift) kapali' 'HKCU:\Control Panel\Accessibility\StickyKeys' 'Flags' '506' 'String' 'signout' -Default)
  (New-Tw 'input.stickykeys.off' 'Klavye' 'Gecis Tuslari kisayolu (NumLock 5 sn) kapali' 'HKCU:\Control Panel\Accessibility\ToggleKeys' 'Flags' '58' 'String' 'signout' -Default)
  (New-Tw 'input.stickykeys.off' 'Klavye' 'Filtre Tuslari kisayolu (sag Shift 8 sn) kapali' 'HKCU:\Control Panel\Accessibility\Keyboard Response' 'Flags' '122' 'String' 'signout' -Default)

  # --- Gorunum
  (New-Tw 'theme.dark'  'Gorunum' 'Uygulamalar koyu tema'  $PERS 'AppsUseLightTheme' 0 'DWord' 'broadcast' -Default)
  (New-Tw 'theme.dark'  'Gorunum' 'Windows (gorev cubugu/Baslat) koyu tema' $PERS 'SystemUsesLightTheme' 0 'DWord' 'broadcast' -Default)
  (New-Tw 'theme.light' 'Gorunum' 'Uygulamalar acik tema' $PERS 'AppsUseLightTheme' 1 'DWord' 'broadcast')
  (New-Tw 'theme.light' 'Gorunum' 'Windows acik tema' $PERS 'SystemUsesLightTheme' 1 'DWord' 'broadcast')
  (New-Tw 'appearance.transparency.off' 'Gorunum' 'Saydamlik efektleri kapali' $PERS 'EnableTransparency' 0 'DWord' 'broadcast')
  (New-Tw 'appearance.accenttitlebar' 'Gorunum' 'Vurgu rengi baslik cubuklarinda' 'HKCU:\Software\Microsoft\Windows\DWM' 'ColorPrevalence' 1 'DWord' 'broadcast')

  # --- Dosya Gezgini
  (New-Tw 'explorer.extensions' 'Dosya Gezgini' 'Dosya uzantilarini goster' $ADV 'HideFileExt' 0 'DWord' 'explorer' -Default)
  (New-Tw 'explorer.hidden'     'Dosya Gezgini' 'Gizli dosyalari goster' $ADV 'Hidden' 1 'DWord' 'explorer')
  (New-Tw 'explorer.thispc'     'Dosya Gezgini' 'Gezgin "Bu Bilgisayar" ile acilsin' $ADV 'LaunchTo' 1 'DWord' 'explorer' -Default)
  (New-Tw 'explorer.compact'    'Dosya Gezgini' 'Kompakt gorunum (satir araligi dar)' $ADV 'UseCompactMode' 1 'DWord' 'explorer')
  (New-Tw 'explorer.classicmenu' 'Dosya Gezgini' 'Klasik sag tik menusu (Windows 10 tarzi, "Daha fazla secenek" yok)' 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32' '' '' 'String' 'explorer' -RemoveKey 'HKCU:\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}')
  (New-Tw 'explorer.shake.off'  'Dosya Gezgini' 'Pencere sallayinca digerlerini kucultme kapali' $ADV 'DisallowShaking' 1 'DWord' 'explorer')

  # --- Gorev cubugu / Baslat
  (New-Tw 'taskbar.left'        'Gorev Cubugu' 'Gorev cubugu simgeleri sola hizali' $ADV 'TaskbarAl' 0 'DWord' 'explorer')
  (New-Tw 'taskbar.endtask'     'Gorev Cubugu' 'Sag tikta "Gorevi sonlandir" secenegi' "$ADV\TaskbarDeveloperSettings" 'TaskbarEndTask' 1 'DWord' 'explorer' -Default)
  (New-Tw 'taskbar.seconds'     'Gorev Cubugu' 'Saatte saniyeleri goster' $ADV 'ShowSecondsInSystemClock' 1 'DWord' 'explorer')
  (New-Tw 'taskbar.taskview.off' 'Gorev Cubugu' 'Gorev Gorunumu dugmesini gizle' $ADV 'ShowTaskViewButton' 0 'DWord' 'explorer')
  (New-Tw 'taskbar.search.icon' 'Gorev Cubugu' 'Arama kutusu yerine sadece simge' 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search' 'SearchboxTaskbarMode' 1 'DWord' 'explorer')
  (New-Tw 'start.norecentfiles' 'Baslat' 'Baslat/Gezgin''de son acilan dosyalari gosterme' $ADV 'Start_TrackDocs' 0 'DWord' 'explorer')

  # --- Sistem
  (New-Tw 'system.longpaths'      'Sistem' '260 karakterden uzun dosya yollarina izin ver' 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' 'LongPathsEnabled' 1 'DWord' 'none' -Default)
  (New-Tw 'system.bsod.details'   'Sistem' 'Mavi ekranda hata parametrelerini goster' 'HKLM:\SYSTEM\CurrentControlSet\Control\CrashControl' 'DisplayParameters' 1 'DWord' 'reboot')
  (New-Tw 'system.verbose'        'Sistem' 'Acilis/kapanista ayrintili durum mesajlari' 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' 'VerboseStatus' 1 'DWord' 'reboot')
  (New-Tw 'system.clipboardhistory' 'Sistem' 'Pano gecmisi (Win+V) acik' 'HKCU:\Software\Microsoft\Clipboard' 'EnableClipboardHistory' 1 'DWord' 'none')
  (New-Tw 'system.fastboot.off'   'Sistem' 'Hizli Baslatma kapali (tam kapanma; cift acilis/surucu sorunlarina iyi gelir, acilis biraz uzar)' 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power' 'HiberbootEnabled' 0 'DWord' 'reboot')

  # --- Oyun
  (New-Tw 'gaming.bgrecord.off' 'Oyun' 'Arka planda oyun kaydi ("Olani kaydet") kapali - performans' 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' 'HistoricalCaptureEnabled' 0 'DWord' 'none' -Default)
  (New-Tw 'gaming.dvr.off'      'Oyun' 'Game Bar ekran kaydi tamamen kapali' 'HKCU:\System\GameConfigStore' 'GameDVR_Enabled' 0 'DWord' 'none')
  (New-Tw 'gaming.dvr.off'      'Oyun' 'Uygulama yakalama kapali' 'HKCU:\Software\Microsoft\Windows\CurrentVersion\GameDVR' 'AppCaptureEnabled' 0 'DWord' 'none')
)
$Conflicts = @(@('numlock.on', 'numlock.off'), @('theme.dark', 'theme.light'))

# ------------------------------------------------------------------ secim
$allGroups = $Items | ForEach-Object { $_.Group } | Select-Object -Unique
if ($Only) {
  $Only = $Only | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ }
  $unknown = $Only | Where-Object { $allGroups -notcontains $_ }
  if ($unknown) { Write-Host "Bilinmeyen secenek(ler): $($unknown -join ', ')  ->  .\Kisisellestir.ps1 -Mode List" -ForegroundColor Red; exit 1 }
  $Selected = @($Items | Where-Object { $Only -contains $_.Group })
} elseif ($Mode -eq 'Apply') { $Selected = @($Items | Where-Object { $_.Default }) }
else { $Selected = @($Items) }

$selGroups = $Selected | ForEach-Object { $_.Group } | Select-Object -Unique
if ($Mode -eq 'Apply') {
  foreach ($c in $Conflicts) { if (($selGroups -contains $c[0]) -and ($selGroups -contains $c[1])) { Write-Host "Celisen secim: $($c[0]) ve $($c[1]) birlikte secilemez." -ForegroundColor Red; exit 1 } }
}

$isAdmin = Test-WinOptAdmin
$needAdmin = @($Selected | Where-Object { $_.Path -notlike 'HKCU:*' })
if ($Mode -eq 'Apply' -and -not $isAdmin -and $needAdmin.Count -gt 0) {
  Write-Host "Su secenekler yonetici ister: $(($needAdmin | ForEach-Object { $_.Group } | Select-Object -Unique) -join ', ')" -ForegroundColor Red
  exit 1
}
if ($Mode -eq 'Revert' -and -not $isAdmin) { Write-Host 'Uyari: yonetici degilsiniz; journal''daki HKLM/acilis ekrani maddeleri geri alinamayabilir.' -ForegroundColor Yellow }

# ------------------------------------------------------------------ yenileme
function Invoke-Refresh([string[]]$Kinds) {
  Update-ShellState
  if ($Kinds -contains 'mouse') {
    $m = Get-ItemProperty 'HKCU:\Control Panel\Mouse'
    [void][WinOpt.Native]::SystemParametersInfo(0x0004, 0, [int[]]@([int]$m.MouseThreshold1, [int]$m.MouseThreshold2, [int]$m.MouseSpeed), 0x02)  # SPI_SETMOUSE
    Write-Host 'Fare ayari aninda uygulandi.' -ForegroundColor Green
  }
  if ($Kinds -contains 'explorer') {
    if ($RestartExplorer) { Write-Host 'Explorer yeniden baslatiliyor...' -ForegroundColor Yellow; Stop-Process -Name explorer -Force; Start-Sleep 2; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe } }
    else { Write-Host 'Gorev cubugu/Gezgin degisiklikleri icin -RestartExplorer ekleyin veya oturumu kapatip acin.' -ForegroundColor Yellow }
  }
  if ($Kinds -contains 'signout') { Write-Host 'Bazi klavye ayarlari oturum kapatip acinca tam etkinlesir.' -ForegroundColor DarkGray }
  if ($Kinds -contains 'reboot')  { Write-Host 'Bazi ayarlar (NumLock acilis, Hizli Baslatma, BSOD) yeniden baslatinca etkinlesir.' -ForegroundColor DarkGray }
}

switch ($Mode) {
  'List' {
    $Items | Group-Object { $_.Group } | ForEach-Object {
      $g = $_.Group[0]
      [pscustomobject]@{ Varsayilan = $(if ($g.Default) { '[V]' } else { '' }); Secenek = $_.Name; Kategori = $g.Cat; Aciklama = $g.Desc; Yetki = $(if (@($_.Group | Where-Object { $_.Path -notlike 'HKCU:*' }).Count) { 'Yonetici' } else { '' }) }
    } | Sort-Object Kategori, Secenek | Format-Table -AutoSize -Wrap | Out-String -Width 200 | Write-Host
    Write-Host "Ornek: .\Kisisellestir.ps1 -Mode Apply -Only numlock.on,explorer.hidden -RestartExplorer" -ForegroundColor Cyan
  }
  'Audit' {
    $rows = Invoke-WinOptAudit $Selected
    # grup bazinda ozet
    Write-Host "`nGrup ozeti (OK = o secenek zaten bu sistemde gecerli):" -ForegroundColor Cyan
    $rows | Group-Object { ($_.Id -split '\|')[0] } | ForEach-Object {
      $st = if (@($_.Group | Where-Object Durum -eq 'ACIK').Count -eq 0) { 'OK' } else { '--' }
      "  {0,-3} {1}" -f $st, $_.Name
    } | Write-Host
  }
  'Apply' {
    $refresh = Invoke-WinOptApply -Items $Selected -Prefix 'kisisel' -NoRestorePoint:($NoRestorePoint -or -not $isAdmin) -RestorePointName 'Kisisellestirme oncesi'
    Invoke-Refresh $refresh
  }
  'Revert' {
    $refresh = Invoke-WinOptRevert -Items $Items -Prefix 'kisisel' -Journal $Journal
    Invoke-Refresh $refresh
  }
}
