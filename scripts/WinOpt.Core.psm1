# WinOpt.Core - ortak tweak motoru (prototip)
# Her madde: Detect (gercek durum) -> Apply -> Verify, onceki durum journal'a yazilir, Revert journal'dan geri alir.
#
# Madde (hashtable) alanlari:
#   Id, Cat, Desc, Type ('Reg' | 'Task' | 'TaskFolder' | 'Service' | 'Custom'), Optional, Refresh ('none'|'broadcast'|'explorer'|'signout'|'reboot')
#   Reg:     Path, Name ('' = varsayilan deger), Value, Kind ('DWord'|'QWord'|'String'|'ExpandString'|'MultiString'|'Binary'), RemoveKeyOnRevert (ops.)
#   Task:    TaskPath, TaskName                (hedef: Disabled)
#   Service: Name, Start ('auto'|'delayed-auto'|'demand'|'disabled')
#   Custom:  Get {param($it) -> @{Display;Applied;Missing;State}}, Set {param($it)}, Undo {param($it,$before)}, Data @{...}
#   Expand:  {param($it) -> madde listesi}  (adaptor basina vb. coklama icin; Type ne olursa olsun)

Set-StrictMode -Off
$script:JournalDir = Join-Path $env:ProgramData 'WinOpt'

function Test-WinOptAdmin {
  ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

# ------------------------------------------------------------------ Registry
function ConvertTo-PropName([string]$Name) { if ([string]::IsNullOrEmpty($Name)) { '(default)' } else { $Name } }

function Get-RegState([string]$Path, [string]$Name) {
  if (-not (Test-Path -LiteralPath $Path)) { return @{ Exists = $false; KeyExisted = $false } }
  $key = Get-Item -LiteralPath $Path
  if ($key.GetValueNames() -notcontains $Name) { return @{ Exists = $false; KeyExisted = $true } }
  $v = $key.GetValue($Name, $null, 'DoNotExpandEnvironmentNames')
  return @{ Exists = $true; KeyExisted = $true; Value = $v; Kind = $key.GetValueKind($Name).ToString() }
}

function Set-RegValue([string]$Path, [string]$Name, $Value, [string]$Kind) {
  if (-not (Test-Path -LiteralPath $Path)) { New-Item -Path $Path -Force | Out-Null }
  New-ItemProperty -LiteralPath $Path -Name (ConvertTo-PropName $Name) -Value $Value -PropertyType $Kind -Force | Out-Null
}

function Restore-RegValue($Path, $Name, $Before, $RemoveKeyOnRevert) {
  if ($Before.Exists) {
    $val = $Before.Value
    switch ($Before.Kind) {
      'DWord' { $val = [int]$val } 'QWord' { $val = [long]$val }
      'Binary' { $val = [byte[]]$val } 'MultiString' { $val = [string[]]$val }
    }
    Set-RegValue $Path $Name $val $Before.Kind
  } else {
    Remove-ItemProperty -LiteralPath $Path -Name (ConvertTo-PropName $Name) -ErrorAction SilentlyContinue
    if (-not $Before.KeyExisted) {
      if ($RemoveKeyOnRevert -and (Test-Path -LiteralPath $RemoveKeyOnRevert)) { Remove-Item -LiteralPath $RemoveKeyOnRevert -Recurse -Force -ErrorAction SilentlyContinue }
      else {
        $k = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
        if ($k -and $k.ValueCount -eq 0 -and $k.SubKeyCount -eq 0) { Remove-Item -LiteralPath $Path -ErrorAction SilentlyContinue }
      }
    }
  }
}

# ------------------------------------------------------------------ Services
function Get-ServiceStartCode([string]$Name) {
  $k = "HKLM:\SYSTEM\CurrentControlSet\Services\$Name"
  if (-not (Test-Path $k)) { return $null }
  $p = Get-ItemProperty $k
  $delayed = ($p.PSObject.Properties.Name -contains 'DelayedAutostart') -and ($p.DelayedAutostart -eq 1)
  switch ([int]$p.Start) {
    0 { 'boot' } 1 { 'system' } 2 { if ($delayed) { 'delayed-auto' } else { 'auto' } } 3 { 'demand' } 4 { 'disabled' } default { "$($p.Start)" }
  }
}
function Set-ServiceStartCode([string]$Name, [string]$Code) {
  $out = & sc.exe config $Name start= $Code 2>&1
  if ($LASTEXITCODE -ne 0) { throw "sc.exe config $Name start= $Code basarisiz: $out" }
}

# ------------------------------------------------------------------ Canli yenileme (Explorer'i yeniden baslatmadan)
if (-not ('WinOpt.Native' -as [type])) {
  Add-Type -Namespace WinOpt -Name Native -MemberDefinition @'
[DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
[DllImport("user32.dll", SetLastError=true)]
public static extern bool SystemParametersInfo(uint uiAction, uint uiParam, int[] pvParam, uint fWinIni);
[DllImport("user32.dll", SetLastError=true)]
public static extern bool SystemParametersInfo(uint uiAction, uint uiParam, IntPtr pvParam, uint fWinIni);
[DllImport("shell32.dll")]
public static extern void SHChangeNotify(int wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
'@
}
function Send-SettingChange([string]$Area) {
  $r = [UIntPtr]::Zero
  [void][WinOpt.Native]::SendMessageTimeout([IntPtr]0xffff, 0x001A, [UIntPtr]::Zero, $Area, 2, 3000, [ref]$r)
}
function Update-ShellState {
  foreach ($a in 'ImmersiveColorSet', 'TraySettings', 'Policy', 'Environment', $null) { Send-SettingChange $a }
  [WinOpt.Native]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)  # SHCNE_ASSOCCHANGED
}

# ------------------------------------------------------------------ Motor
function Expand-WinOptItems($Items) {
  foreach ($item in $Items) {
    if (-not $item.Handler) { $item.Handler = $item.Id }   # klonlar handler'i miras alir
    if ($item.Expand) { & $item.Expand $item }
    elseif ($item.Type -eq 'TaskFolder') {
      Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { $_.TaskPath -like "$($item.Folder)*" } | ForEach-Object {
        @{ Id = "$($item.Id):$($_.TaskName)"; Cat = $item.Cat; Desc = "$($item.Desc) [$($_.TaskName)]"; Type = 'Task'; TaskPath = $_.TaskPath; TaskName = $_.TaskName; Optional = $item.Optional; Refresh = 'none' }
      }
    } else { $item }
  }
}

function Get-WinOptState($it) {
  switch ($it.Type) {
    'Reg' {
      $s = Get-RegState $it.Path $it.Name
      return @{ Display = $(if ($s.Exists) { "$($s.Value)" } else { '<yok>' }); Applied = ($s.Exists -and "$($s.Value)" -eq "$($it.Value)"); State = $s }
    }
    'Task' {
      $t = Get-ScheduledTask -TaskPath $it.TaskPath -TaskName $it.TaskName -ErrorAction SilentlyContinue
      if (-not $t) { return @{ Display = '<gorev yok>'; Applied = $true; Missing = $true } }
      return @{ Display = "$($t.State)"; Applied = ($t.State -eq 'Disabled'); State = @{ State = "$($t.State)" } }
    }
    'Service' {
      $code = Get-ServiceStartCode $it.Name
      if (-not $code) { return @{ Display = '<servis yok>'; Applied = $true; Missing = $true } }
      $running = (Get-Service -Name $it.Name -ErrorAction SilentlyContinue).Status -eq 'Running'
      return @{ Display = "$code$(if($running){' (calisiyor)'})"; Applied = ($code -eq $it.Start); State = @{ Start = $code; Running = $running } }
    }
    'Custom' { return (& $it.Get $it) }
  }
}

function Get-WinOptTarget($it) {
  switch ($it.Type) { 'Reg' { "$($it.Value)" } 'Task' { 'Disabled' } 'Service' { $it.Start } 'Custom' { "$($it.TargetDisplay)" } }
}

function Invoke-WinOptAudit($Items) {
  $rows = foreach ($it in (Expand-WinOptItems $Items)) {
    try { $c = Get-WinOptState $it } catch { $c = @{ Display = "HATA: $($_.Exception.Message)"; Applied = $false } }
    [pscustomobject]@{
      Durum = $(if ($c.Missing) { 'YOK' } elseif ($c.Applied) { 'OK' } else { 'ACIK' })
      Id = $it.Id; Kategori = $it.Cat; Madde = $it.Desc; Simdi = $c.Display; Hedef = (Get-WinOptTarget $it)
    }
  }
  $rows | Sort-Object Durum, Kategori | Format-Table Durum, Kategori, Madde, Simdi, Hedef -AutoSize -Wrap | Out-String -Width 220 | Write-Host
  Write-Host ("Toplam {0} madde | uygulanmamis: {1} | zaten uygun: {2}" -f @($rows).Count, @($rows | Where-Object Durum -eq 'ACIK').Count, @($rows | Where-Object Durum -eq 'OK').Count) -ForegroundColor Cyan
  return $rows
}

function New-WinOptRestorePoint([string]$Description) {
  $srKey = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore'
  $old = Get-RegState $srKey 'SystemRestorePointCreationFrequency'
  try {
    Enable-ComputerRestore -Drive "$env:SystemDrive\" -ErrorAction SilentlyContinue
    Set-RegValue $srKey 'SystemRestorePointCreationFrequency' 0 'DWord'
    Checkpoint-Computer -Description $Description -RestorePointType MODIFY_SETTINGS -ErrorAction Stop
    Write-Host 'Geri yukleme noktasi olusturuldu.' -ForegroundColor Green
  } catch {
    Write-Host "Geri yukleme noktasi olusturulamadi: $($_.Exception.Message) (journal ile geri alma yine calisir)" -ForegroundColor Yellow
  } finally {
    Restore-RegValue $srKey 'SystemRestorePointCreationFrequency' $old $null
  }
}

function Invoke-WinOptApply {
  param($Items, [string]$Prefix, [switch]$NoRestorePoint, [string]$RestorePointName = 'WinOpt')
  New-Item -ItemType Directory -Force -Path $script:JournalDir | Out-Null
  if (-not $NoRestorePoint) { New-WinOptRestorePoint "WinOpt - $RestorePointName" }

  $cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $journalPath = Join-Path $script:JournalDir ("{0}-journal-{1}.json" -f $Prefix, (Get-Date -Format 'yyyyMMdd-HHmmss'))
  $entries = New-Object System.Collections.ArrayList
  $results = New-Object System.Collections.ArrayList
  $refresh = New-Object System.Collections.Generic.HashSet[string]

  foreach ($it in (Expand-WinOptItems $Items)) {
    try { $c = Get-WinOptState $it } catch { [void]$results.Add([pscustomobject]@{ Sonuc = 'HATA'; Madde = $it.Desc; Not = "okuma: $($_.Exception.Message)" }); continue }
    if ($c.Missing) { [void]$results.Add([pscustomobject]@{ Sonuc = 'ATLANDI'; Madde = $it.Desc; Not = 'Bu sistemde yok' }); continue }
    if ($c.Applied) { [void]$results.Add([pscustomobject]@{ Sonuc = 'ZATEN'; Madde = $it.Desc; Not = '' }); continue }

    $entry = @{ Id = $it.Id; Type = $it.Type; Desc = $it.Desc; Before = $c.State; Refresh = $it.Refresh }
    switch ($it.Type) {
      'Reg' { $entry.Path = $it.Path; $entry.Name = $it.Name; $entry.RemoveKeyOnRevert = $it.RemoveKeyOnRevert }
      'Task' { $entry.TaskPath = $it.TaskPath; $entry.TaskName = $it.TaskName }
      'Service' { $entry.Name = $it.Name }
      'Custom' { $entry.Data = $it.Data; $entry.Handler = $it.Handler }
    }
    try {
      switch ($it.Type) {
        'Reg'     { Set-RegValue $it.Path $it.Name $it.Value $it.Kind }
        'Task'    { Disable-ScheduledTask -TaskPath $it.TaskPath -TaskName $it.TaskName | Out-Null }
        'Service' { Set-ServiceStartCode $it.Name $it.Start; if ($it.Start -eq 'disabled') { Stop-Service -Name $it.Name -Force -ErrorAction SilentlyContinue } }
        'Custom'  { & $it.Set $it }
      }
      [void]$entries.Add($entry)
      if ($it.Refresh) { [void]$refresh.Add($it.Refresh) }
      $after = Get-WinOptState $it
      [void]$results.Add([pscustomobject]@{ Sonuc = $(if ($after.Applied) { 'UYGULANDI' } else { 'DOGRULANAMADI' }); Madde = $it.Desc; Not = "simdi: $($after.Display)" })
    } catch {
      [void]$results.Add([pscustomobject]@{ Sonuc = 'HATA'; Madde = $it.Desc; Not = $_.Exception.Message })
    }
    # her adimda yaz: yarida kesilse bile geri alinabilir
    @{ CreatedAt = (Get-Date).ToString('o'); Build = "$($cv.CurrentBuild).$($cv.UBR)"; Prefix = $Prefix; Entries = $entries } | ConvertTo-Json -Depth 8 | Set-Content -Path $journalPath -Encoding UTF8
  }

  $results | Format-Table -AutoSize -Wrap | Out-String -Width 220 | Write-Host
  if ($entries.Count -gt 0) { Write-Host "Journal: $journalPath" -ForegroundColor Cyan } else { Remove-Item $journalPath -ErrorAction SilentlyContinue; Write-Host 'Degisecek bir sey yoktu.' -ForegroundColor Cyan }
  return ,@($refresh)
}

function Invoke-WinOptRevert {
  param($Items, [string]$Prefix, [string]$Journal)
  if (-not $Journal) {
    $latest = Get-ChildItem -Path $script:JournalDir -Filter "$Prefix-journal-*.json" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $latest) { Write-Host "Geri alinacak journal yok ($script:JournalDir\$Prefix-journal-*.json)" -ForegroundColor Red; return @() }
    $Journal = $latest.FullName
  }
  Write-Host "Geri aliniyor: $Journal" -ForegroundColor Cyan
  $data = Get-Content $Journal -Raw | ConvertFrom-Json
  $entries = @($data.Entries); [array]::Reverse($entries)
  # Custom geri alma: handler adina gore (katalogun su anki genislemesinden bagimsiz); veriler journal'dan gelir
  $handlers = @{}
  foreach ($it in $Items) { $h = if ($it.Handler) { $it.Handler } else { $it.Id }; if ($it.Type -eq 'Custom' -and -not $handlers.ContainsKey($h)) { $handlers[$h] = $it } }
  $refresh = New-Object System.Collections.Generic.HashSet[string]
  $failed = 0

  foreach ($e in $entries) {
    try {
      switch ($e.Type) {
        'Reg' { Restore-RegValue $e.Path $e.Name $e.Before $e.RemoveKeyOnRevert }
        'Task' { if ($e.Before.State -ne 'Disabled') { Enable-ScheduledTask -TaskPath $e.TaskPath -TaskName $e.TaskName | Out-Null } }
        'Service' { Set-ServiceStartCode $e.Name $e.Before.Start; if ($e.Before.Running) { Start-Service -Name $e.Name -ErrorAction SilentlyContinue } }
        'Custom' {
          $h = $handlers["$($e.Handler)"]
          if (-not $h) { throw "geri alma isleyicisi bulunamadi: $($e.Handler)" }
          $it = $h.Clone(); $it.Data = $e.Data
          & $it.Undo $it $e.Before
        }
      }
      if ($e.Refresh) { [void]$refresh.Add($e.Refresh) }
      Write-Host "GERI ALINDI  $($e.Desc)" -ForegroundColor Green
    } catch { $failed++; Write-Host "HATA         $($e.Desc): $($_.Exception.Message)" -ForegroundColor Red }
  }
  if ($failed -eq 0) { Rename-Item -Path $Journal -NewName ((Split-Path $Journal -Leaf) + '.reverted') -ErrorAction SilentlyContinue }
  else { Write-Host "$failed madde geri alinamadi; journal yerinde birakildi." -ForegroundColor Yellow }
  return ,@($refresh)
}

Export-ModuleMember -Function *
