<#
.SYNOPSIS
  Ag optimizasyonu (prototip). Sadece kanitli/etkili ayarlar; placebo tweak'ler (Nagle, NetworkThrottlingIndex,
  "%20 bant genisligi", IPv6 kapatma, TCP auto-tuning kapatma) BILEREK yok.

.KULLANIM (Yonetici PowerShell, kendi hesabinizla):
  .\Ag-Optimize.ps1 -Mode Benchmark                 # DNS hiz testi + ping/jitter/kayip (hicbir sey degistirmez)
  .\Ag-Optimize.ps1 -Mode Audit                     # mevcut durum raporu
  .\Ag-Optimize.ps1 -Mode Apply -Dns Cloudflare     # uygula (Cloudflare | Quad9 | Google | AdGuard | Degistirme)
  .\Ag-Optimize.ps1 -Mode Apply -IncludeOptional    # + NetBIOS kapatma, interrupt moderation kapatma
  .\Ag-Optimize.ps1 -Mode Revert                    # son ag journal'ini birebir geri al

  Not: Ethernet kart ayarlari degisince kart bir kez yeniden baslatilir (1-3 sn baglanti kopar).
  Not: VPN (ProtonVPN vb.) bagliyken DNS sorgulari VPN'in DNS'ine gider; buradaki DNS ayari VPN kapaliyken gecerlidir.
#>
[CmdletBinding()]
param(
  [ValidateSet('Audit','Apply','Revert','Benchmark')] [string]$Mode = 'Audit',
  [ValidateSet('Cloudflare','Quad9','Google','AdGuard','Degistirme')] [string]$Dns = 'Cloudflare',
  [switch]$IncludeOptional,
  [switch]$NoRestorePoint,
  [string]$Journal
)
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'WinOpt.Core.psm1') -Force -DisableNameChecking

$Providers = @{
  Cloudflare = @{ V4 = '1.1.1.1','1.0.0.1';         V6 = '2606:4700:4700::1111','2606:4700:4700::1001'; Tpl = 'https://cloudflare-dns.com/dns-query' }
  Quad9      = @{ V4 = '9.9.9.9','149.112.112.112'; V6 = '2620:fe::fe','2620:fe::9';                     Tpl = 'https://dns.quad9.net/dns-query' }
  Google     = @{ V4 = '8.8.8.8','8.8.4.4';         V6 = '2001:4860:4860::8888','2001:4860:4860::8844'; Tpl = 'https://dns.google/dns-query' }
  AdGuard    = @{ V4 = '94.140.14.14','94.140.15.15'; V6 = '2a10:50c0::ad1:ff','2a10:50c0::ad2:ff';    Tpl = 'https://dns.adguard-dns.com/dns-query' }
}

$script:TouchedAdapters = New-Object System.Collections.Generic.HashSet[string]

function Get-PhysicalAdapters { Get-NetAdapter -Physical -ErrorAction SilentlyContinue | Where-Object { $_.Status -ne 'Disabled' } }
# DIKKAT: -RegistryKeyword joker karakter kabul eder ('*EEE' -> 'AdvancedEEE' ile de eslesir). Daima tam eslesme kullan.
function Get-NicProp([string]$Adapter, [string]$Keyword) {
  Get-NetAdapterAdvancedProperty -Name $Adapter -AllProperties -ErrorAction SilentlyContinue | Where-Object { $_.RegistryKeyword -ceq $Keyword } | Select-Object -First 1
}
function Set-NicProp([string]$Adapter, [string]$Keyword, $Value) {
  $p = Get-NicProp $Adapter $Keyword
  if (-not $p) { throw "Ozellik bulunamadi: $Adapter / $Keyword" }
  $p | Set-NetAdapterAdvancedProperty -RegistryValue $Value -NoRestart
}

# ------------------------------------------------------------------ BENCHMARK (salt okunur)
function Invoke-Benchmark {
  $domains = 'google.com','youtube.com','wikipedia.org','github.com','discord.com','steamcommunity.com','microsoft.com','cloudflare.com','trendyol.com','eksisozluk.com'
  $current = Get-DnsClientServerAddress -AddressFamily IPv4 | Where-Object { $_.ServerAddresses } | ForEach-Object { $_.ServerAddresses } | Select-Object -Unique
  $targets = [ordered]@{}
  foreach ($s in $current) { $targets["Mevcut ($s)"] = $s }
  foreach ($p in 'Cloudflare','Quad9','Google','AdGuard') { $targets[$p] = $Providers[$p].V4[0] }

  Write-Host "DNS hiz testi (UDP, $($domains.Count) alan adi x 3 tur; ilk tur soguk onbellek)..." -ForegroundColor Cyan
  $res = foreach ($name in $targets.Keys) {
    $srv = $targets[$name]; $times = @(); $fail = 0
    foreach ($round in 1..3) {
      foreach ($d in $domains) {
        try {
          $ms = (Measure-Command { Resolve-DnsName -Name $d -Server $srv -Type A -DnsOnly -NoHostsFile -QuickTimeout -ErrorAction Stop | Out-Null }).TotalMilliseconds
          $times += $ms
        } catch { $fail++ }
      }
    }
    $sorted = $times | Sort-Object
    [pscustomobject]@{
      Sunucu = $name; IP = $srv
      'Medyan ms' = $(if ($sorted) { [math]::Round($sorted[[int][math]::Floor($sorted.Count / 2)], 1) } else { $null })
      'Ort ms' = $(if ($times) { [math]::Round(($times | Measure-Object -Average).Average, 1) } else { $null })
      'En kotu ms' = $(if ($sorted) { [math]::Round($sorted[-1], 1) } else { $null })
      Hata = $fail
    }
  }
  $res | Sort-Object { if ($_.'Medyan ms' -eq $null) { 99999 } else { $_.'Medyan ms' } } | Format-Table -AutoSize | Out-String | Write-Host
  $ok = @($res | Where-Object { $_.'Medyan ms' -ne $null } | Sort-Object 'Medyan ms')
  $best = $ok | Where-Object { $_.Sunucu -in 'Cloudflare','Quad9','Google','AdGuard' } | Select-Object -First 1
  $spread = if ($ok.Count -gt 1) { $ok[-1].'Medyan ms' - $ok[0].'Medyan ms' } else { 0 }
  if ($spread -lt 5) {
    Write-Host "Sunucular arasindaki fark $([math]::Round($spread,1)) ms: olcum gurultusu seviyesinde. Hiz acisindan fark yok; gizlilik/filtreleme tercihine gore secin." -ForegroundColor Yellow
    Write-Host 'Tum sunucular ayni sureyi veriyorsa sorgular araya giren bir VPN/DNS korumasi tarafindan yonlendiriliyordur.' -ForegroundColor Yellow
  } elseif ($best) { Write-Host "Oneri: -Dns $($best.Sunucu)  (medyan $($best.'Medyan ms') ms)" -ForegroundColor Green }

  Write-Host "`nPing / jitter / paket kaybi (20 paket)..." -ForegroundColor Cyan
  $gw = (Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue | Sort-Object RouteMetric | Where-Object { $_.NextHop -ne '0.0.0.0' } | Select-Object -First 1).NextHop
  $pingTargets = [ordered]@{}
  if ($gw) { $pingTargets["Modem/Router ($gw)"] = $gw }
  $pingTargets['Cloudflare 1.1.1.1'] = '1.1.1.1'
  $pingTargets['Google 8.8.8.8'] = '8.8.8.8'
  $pingRows = foreach ($n in $pingTargets.Keys) {
    $r = @(Test-Connection -ComputerName $pingTargets[$n] -Count 20 -ErrorAction SilentlyContinue)
    $rt = @($r | ForEach-Object { [double]$_.ResponseTime })
    $jit = 0; if ($rt.Count -gt 1) { $d = for ($i = 1; $i -lt $rt.Count; $i++) { [math]::Abs($rt[$i] - $rt[$i-1]) }; $jit = ($d | Measure-Object -Average).Average }
    [pscustomobject]@{ Hedef = $n; 'Ort ms' = $(if ($rt) { [math]::Round(($rt | Measure-Object -Average).Average, 1) }); 'Min' = $(if ($rt) { ($rt | Measure-Object -Minimum).Minimum }); 'Max' = $(if ($rt) { ($rt | Measure-Object -Maximum).Maximum }); 'Jitter ms' = [math]::Round($jit, 1); 'Kayip %' = [math]::Round((20 - $rt.Count) / 20 * 100, 0) }
  }
  $pingRows | Format-Table -AutoSize | Out-String | Write-Host
  $vpn = Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object { $_.Status -eq 'Up' -and $_.InterfaceDescription -match 'WireGuard|TAP|Wintun|OpenVPN|VPN' }
  if ($vpn) { Write-Host "Not: VPN aktif ($($vpn.Name -join ', ')). Sonuclar VPN tuneli uzerinden olculmus olabilir." -ForegroundColor Yellow }
  Write-Host 'Not: Oyunda ani gecikme sicramalari (bufferbloat) icin asil cozum modemde SQM/Smart Queue ayaridir; PC tarafinda cozulemez.' -ForegroundColor DarkGray
}

# ------------------------------------------------------------------ KATALOG
function New-NicItem([string]$Keyword, [string]$Target, [string]$Desc, [bool]$Optional = $false) {
  @{
    Id = "nic.$Keyword"; Cat = 'Ethernet/Wi-Fi Karti'; Desc = $Desc; Type = 'Custom'; Optional = $Optional; Refresh = 'none'
    Expand = {
      param($base)
      foreach ($a in (Get-PhysicalAdapters)) {
        $p = Get-NicProp $a.Name $base.Keyword
        if (-not $p -or -not $p.DisplayName) { continue }   # gizli/surucuye ozel ic ayarlara dokunma
        $valid = @($p.ValidRegistryValues)
        if ($valid.Count -gt 0 -and $valid -notcontains $base.Target) { continue }
        $copy = $base.Clone(); $copy.Remove('Expand')
        $copy.Id = "nic.$($base.Keyword).$($a.InterfaceGuid)"
        $copy.Desc = "$($base.Desc) [$($a.Name): $($p.DisplayName)]"
        $copy.Data = @{ Adapter = $a.Name; Keyword = $base.Keyword; Target = $base.Target }
        $copy.TargetDisplay = $base.Target
        $copy
      }
    }
    Keyword = $Keyword; Target = $Target
    Get = {
      param($it)
      $p = Get-NicProp $it.Data.Adapter $it.Data.Keyword
      if (-not $p) { return @{ Display = '<yok>'; Missing = $true; Applied = $true } }
      $v = "$(@($p.RegistryValue)[0])"
      @{ Display = "$v ($($p.DisplayValue))"; Applied = ($v -eq "$($it.Data.Target)"); State = @{ Value = $v } }
    }
    Set  = { param($it) Set-NicProp $it.Data.Adapter $it.Data.Keyword $it.Data.Target; [void]$script:TouchedAdapters.Add($it.Data.Adapter) }
    Undo = { param($it, $b) Set-NicProp $it.Data.Adapter $it.Data.Keyword $b.Value; [void]$script:TouchedAdapters.Add($it.Data.Adapter) }
  }
}

$Items = New-Object System.Collections.ArrayList

# --- Ethernet kart guc tasarrufu (gecikme/baglanti kopmasi kaynagi; masaustunde gereksiz)
[void]$Items.Add((New-NicItem '*EEE'                '0' 'Enerji Tasarruflu Ethernet (EEE) kapali'))
[void]$Items.Add((New-NicItem 'EnableGreenEthernet' '0' 'Yesil Ethernet kapali (Realtek)'))
[void]$Items.Add((New-NicItem 'GigaLite'            '0' 'Gigabit Lite kapali (Realtek, 500 Mbps moduna dusme)'))
[void]$Items.Add((New-NicItem 'PowerSavingMode'     '0' 'Kart guc tasarruf modu kapali (Realtek)'))
[void]$Items.Add((New-NicItem 'AutoDisableGigabit'  '0' 'Guc tasarrufunda Gigabit''i otomatik kapatma: kapali (Realtek)'))
[void]$Items.Add((New-NicItem 'AdvancedEEE'         '0' 'Gelismis EEE kapali (Realtek)'))
[void]$Items.Add((New-NicItem 'EEELinkAdvertisement' '0' 'EEE baglanti ilani kapali (Intel)'))
[void]$Items.Add((New-NicItem 'ULPMode'             '0' 'Ultra Low Power modu kapali (Intel)'))
# --- Istege bagli: interrupt moderation (daha dusuk gecikme <-> daha yuksek CPU kullanimi; once olcun)
[void]$Items.Add((New-NicItem '*InterruptModeration' '0' 'Interrupt moderation kapali (dusuk gecikme, daha fazla CPU)' $true))

# --- Wi-Fi guc tasarrufu (prizdeyken Maksimum Performans) - sadece kablosuz kart varsa
[void]$Items.Add(@{
  Id = 'wifi.power.ac'; Cat = 'Ethernet/Wi-Fi Karti'; Desc = 'Wi-Fi guc tasarrufu: prizdeyken Maksimum Performans'; Type = 'Custom'; TargetDisplay = '0 (Maks. performans)'; Refresh = 'none'
  Expand = { param($b) if (Get-NetAdapter -Physical -ErrorAction SilentlyContinue | Where-Object { $_.PhysicalMediaType -match '802\.11' }) { $c = $b.Clone(); $c.Remove('Expand'); $c } }
  Get = {
    param($it)
    $out = (& powercfg /query SCHEME_CURRENT 19cbb8fa-5279-450e-9fac-8a3d5fedd0c1 12bbebe6-58d6-4636-95bb-3217ef867c1a) -join "`n"
    $hex = [regex]::Matches($out, '0x[0-9a-fA-F]{8}') | ForEach-Object { $_.Value }
    if ($hex.Count -lt 2) { return @{ Display = '<okunamadi>'; Missing = $true; Applied = $true } }
    $ac = [Convert]::ToInt32($hex[-2], 16)
    @{ Display = "$ac"; Applied = ($ac -eq 0); State = @{ Ac = $ac } }
  }
  Set  = { param($it) & powercfg /setacvalueindex SCHEME_CURRENT 19cbb8fa-5279-450e-9fac-8a3d5fedd0c1 12bbebe6-58d6-4636-95bb-3217ef867c1a 0; & powercfg /setactive SCHEME_CURRENT }
  Undo = { param($it, $b) & powercfg /setacvalueindex SCHEME_CURRENT 19cbb8fa-5279-450e-9fac-8a3d5fedd0c1 12bbebe6-58d6-4636-95bb-3217ef867c1a $b.Ac; & powercfg /setactive SCHEME_CURRENT }
})

# --- TCP saglik kontrolleri (biri "optimize" diye bozduysa varsayilana dondurur)
[void]$Items.Add(@{
  Id = 'tcp.autotuning'; Cat = 'TCP'; Desc = 'TCP pencere otomatik ayari: Normal (varsayilan, en iyisi)'; Type = 'Custom'; TargetDisplay = 'Normal'; Refresh = 'none'
  Get = { param($it) $v = "$((Get-NetTCPSetting -SettingName Internet -ErrorAction SilentlyContinue).AutoTuningLevelLocal)"; if (-not $v) { $v = "$((Get-NetTCPSetting | Select-Object -First 1).AutoTuningLevelLocal)" }; @{ Display = $v; Applied = ($v -eq 'Normal'); State = @{ Level = $v } } }
  Set  = { param($it) & netsh int tcp set global autotuninglevel=normal | Out-Null }
  Undo = { param($it, $b) & netsh int tcp set global "autotuninglevel=$("$($b.Level)".ToLower())" | Out-Null }
})
[void]$Items.Add(@{
  Id = 'tcp.rss'; Cat = 'TCP'; Desc = 'Receive Side Scaling (cok cekirdekli paket isleme): Acik'; Type = 'Custom'; TargetDisplay = 'Enabled'; Refresh = 'none'
  Get = { param($it) $v = "$((Get-NetOffloadGlobalSetting).ReceiveSideScaling)"; @{ Display = $v; Applied = ($v -eq 'Enabled'); State = @{ V = $v } } }
  Set  = { param($it) Set-NetOffloadGlobalSetting -ReceiveSideScaling Enabled }
  Undo = { param($it, $b) Set-NetOffloadGlobalSetting -ReceiveSideScaling $b.V }
})

# --- Guvenlik: isim zehirlemesi (LLMNR/NetBIOS) saldirilarina karsi
[void]$Items.Add(@{ Id = 'sec.llmnr'; Cat = 'Ag Guvenligi'; Desc = 'LLMNR kapali (yerel agda isim zehirlemesine karsi)'; Type = 'Reg'; Path = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\DNSClient'; Name = 'EnableMulticast'; Value = 0; Kind = 'DWord'; Refresh = 'none' })
[void]$Items.Add(@{
  Id = 'sec.netbios'; Cat = 'Ag Guvenligi'; Desc = 'NetBIOS over TCP/IP kapali (eski NAS/yazici isimle bulunamayabilir)'; Type = 'Reg'; Optional = $true; Refresh = 'none'
  Expand = {
    param($b)
    foreach ($a in (Get-PhysicalAdapters)) {
      $c = $b.Clone(); $c.Remove('Expand')
      $c.Id = "sec.netbios.$($a.InterfaceGuid)"; $c.Desc = "$($b.Desc) [$($a.Name)]"
      $c.Path = "HKLM:\SYSTEM\CurrentControlSet\Services\NetBT\Parameters\Interfaces\Tcpip_$($a.InterfaceGuid)"
      $c.Name = 'NetbiosOptions'; $c.Value = 2; $c.Kind = 'DWord'
      if (Test-Path $c.Path) { $c }
    }
  }
})

# --- DNS + DoH
if ($Dns -ne 'Degistirme' -or $Mode -eq 'Revert') {
  # Revert'te isleyicilerin var olmasi yeterli; geri alinacak degerler journal'dan gelir
  $prov = $Providers[$(if ($Dns -eq 'Degistirme') { 'Cloudflare' } else { $Dns })]
  [void]$Items.Add(@{
    Id = 'dns.servers'; Cat = 'DNS'; Desc = "DNS sunuculari: $Dns"; Type = 'Custom'; Refresh = 'none'
    Expand = {
      param($b)
      foreach ($a in (Get-PhysicalAdapters | Where-Object { $_.Status -eq 'Up' })) {
        $c = $b.Clone(); $c.Remove('Expand')
        $c.Id = "dns.servers.$($a.InterfaceGuid)"; $c.Desc = "$($b.Desc) [$($a.Name)]"
        $c.Data = @{ Index = $a.ifIndex; Guid = "$($a.InterfaceGuid)"; Servers = @($prov.V4 + $prov.V6) }
        $c.TargetDisplay = ($prov.V4 -join ', ')
        $c
      }
    }
    Get = {
      param($it)
      $g = $it.Data.Guid
      $s4 = "$((Get-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\$g" -ErrorAction SilentlyContinue).NameServer)"
      $s6 = "$((Get-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\Interfaces\$g" -ErrorAction SilentlyContinue).NameServer)"
      $cur = @(Get-DnsClientServerAddress -InterfaceIndex $it.Data.Index -AddressFamily IPv4 -ErrorAction SilentlyContinue | ForEach-Object { $_.ServerAddresses })
      $want = @($it.Data.Servers | Where-Object { $_ -notmatch ':' })
      $applied = (@(Compare-Object $cur $want).Count -eq 0)
      @{ Display = "$($cur -join ', ')$(if (-not $s4) {' (DHCP)'})"; Applied = $applied; State = @{ StaticV4 = $s4; StaticV6 = $s6 } }
    }
    Set  = { param($it) Set-DnsClientServerAddress -InterfaceIndex $it.Data.Index -ServerAddresses $it.Data.Servers; Clear-DnsClientCache }
    Undo = {
      param($it, $b)
      if (-not $b.StaticV4 -and -not $b.StaticV6) { Set-DnsClientServerAddress -InterfaceIndex $it.Data.Index -ResetServerAddresses }
      else { Set-DnsClientServerAddress -InterfaceIndex $it.Data.Index -ServerAddresses @(("$($b.StaticV4),$($b.StaticV6)" -split '[,\s]+') | Where-Object { $_ }) }
      Clear-DnsClientCache
    }
  })

  foreach ($ip in @($prov.V4 + $prov.V6)) {
    [void]$Items.Add(@{
      Id = "doh.server.$ip"; Handler = 'doh.server'; Cat = 'DNS'; Desc = "DoH (sifreli DNS) otomatik yukseltme: $ip"; Type = 'Custom'; TargetDisplay = 'AutoUpgrade=True, UDP geri dusme=False'; Refresh = 'none'
      Data = @{ Ip = $ip; Tpl = $prov.Tpl }
      Get = {
        param($it)
        $d = Get-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -ErrorAction SilentlyContinue
        if (-not $d) { return @{ Display = '<tanimsiz>'; Applied = $false; State = @{ Exists = $false } } }
        @{ Display = "AutoUpgrade=$($d.AutoUpgrade) Fallback=$($d.AllowFallbackToUdp)"; Applied = ($d.AutoUpgrade -and -not $d.AllowFallbackToUdp -and $d.DohTemplate -eq $it.Data.Tpl)
           State = @{ Exists = $true; AutoUpgrade = [bool]$d.AutoUpgrade; Fallback = [bool]$d.AllowFallbackToUdp; Tpl = $d.DohTemplate } }
      }
      Set = {
        param($it)
        if (Get-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -ErrorAction SilentlyContinue) { Set-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -DohTemplate $it.Data.Tpl -AutoUpgrade $true -AllowFallbackToUdp $false }
        else { Add-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -DohTemplate $it.Data.Tpl -AutoUpgrade $true -AllowFallbackToUdp $false }
      }
      Undo = {
        param($it, $b)
        if (-not $b.Exists) { Remove-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -ErrorAction SilentlyContinue }
        else { Set-DnsClientDohServerAddress -ServerAddress $it.Data.Ip -DohTemplate $b.Tpl -AutoUpgrade $b.AutoUpgrade -AllowFallbackToUdp $b.Fallback }
      }
    })
  }

  # Ayarlar > Ag > DNS "Yalnizca sifreli (HTTPS uzerinden DNS)" karsiligi (arayuz basina)
  [void]$Items.Add(@{
    Id = 'doh.iface'; Cat = 'DNS'; Desc = 'Arayuzde sifreli DNS zorunlu (Ayarlar: Yalnizca sifreli)'; Type = 'Reg'; Refresh = 'none'
    Expand = {
      param($b)
      foreach ($a in (Get-PhysicalAdapters | Where-Object { $_.Status -eq 'Up' })) {
        foreach ($ip in @($prov.V4 + $prov.V6)) {
          $c = $b.Clone(); $c.Remove('Expand')
          $fam = if ($ip -match ':') { 'Doh6' } else { 'Doh' }
          $c.Id = "doh.iface.$($a.InterfaceGuid).$ip"; $c.Desc = "$($b.Desc) [$($a.Name) -> $ip]"
          $c.Path = "HKLM:\SYSTEM\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters\$($a.InterfaceGuid)\DohInterfaceSettings\$fam\$ip"
          $c.Name = 'DohFlags'; $c.Value = 1; $c.Kind = 'QWord'
          $c
        }
      }
    }
  })
}

if (-not $IncludeOptional) { $Selected = @($Items | Where-Object { -not $_.Optional }) } else { $Selected = @($Items) }

# ------------------------------------------------------------------ CALISTIR
if ($Mode -in 'Apply','Revert' -and -not (Test-WinOptAdmin)) { Write-Host 'Bu mod yonetici yetkisi ister.' -ForegroundColor Red; exit 1 }

function Restart-TouchedAdapters {
  foreach ($n in $script:TouchedAdapters) {
    Write-Host "Ag karti yeniden baslatiliyor: $n (birkac saniye baglanti kopar)" -ForegroundColor Yellow
    Restart-NetAdapter -Name $n -Confirm:$false
  }
  if ($script:TouchedAdapters.Count -gt 0) { Start-Sleep -Seconds 5; Clear-DnsClientCache }
}

switch ($Mode) {
  'Benchmark' { Invoke-Benchmark }
  'Audit' {
    [void](Invoke-WinOptAudit $Selected)
    Write-Host 'Bilerek dokunulmayanlar: Nagle/TcpAckFrequency, NetworkThrottlingIndex, QoS %20, IPv6, MTU, offload ayarlari (kanitsiz veya zararli).' -ForegroundColor DarkGray
    if (-not $IncludeOptional) { Write-Host 'Istege bagli maddeler (NetBIOS, interrupt moderation) icin -IncludeOptional ekleyin.' -ForegroundColor DarkGray }
  }
  'Apply'  { [void](Invoke-WinOptApply -Items $Selected -Prefix 'ag' -NoRestorePoint:$NoRestorePoint -RestorePointName 'Ag optimizasyonu oncesi'); Restart-TouchedAdapters; Write-Host 'Sonucu gormek icin: .\Ag-Optimize.ps1 -Mode Benchmark' -ForegroundColor Cyan }
  'Revert' { [void](Invoke-WinOptRevert -Items $Items -Prefix 'ag' -Journal $Journal); Restart-TouchedAdapters }
}
