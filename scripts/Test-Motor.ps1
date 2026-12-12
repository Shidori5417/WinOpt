# WinOpt.Core motor testi - sadece HKCU:\Software\WinOptTest altinda calisir, gercek ayarlara dokunmaz.
$ErrorActionPreference = 'Stop'
Import-Module (Join-Path $PSScriptRoot 'WinOpt.Core.psm1') -Force -DisableNameChecking
$root = 'HKCU:\Software\WinOptTest'
Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
New-Item "$root\Mevcut" -Force | Out-Null
Set-ItemProperty "$root\Mevcut" -Name 'Deger' -Value 'eski' -Type String
Set-ItemProperty "$root\Mevcut" -Name 'Sayi' -Value 7 -Type DWord
$script:CustomStore = @{ a = 'A0'; b = 'B0' }

$items = @(
  @{ Id = 't.str';    Cat = 'Test'; Desc = 'Var olan string degisir';  Type = 'Reg'; Path = "$root\Mevcut"; Name = 'Deger'; Value = 'yeni'; Kind = 'String' }
  @{ Id = 't.dword';  Cat = 'Test'; Desc = 'Var olan DWord degisir';   Type = 'Reg'; Path = "$root\Mevcut"; Name = 'Sayi'; Value = 0; Kind = 'DWord' }
  @{ Id = 't.newval'; Cat = 'Test'; Desc = 'Yeni deger (anahtar var)'; Type = 'Reg'; Path = "$root\Mevcut"; Name = 'YeniDeger'; Value = 1; Kind = 'DWord' }
  @{ Id = 't.newkey'; Cat = 'Test'; Desc = 'Yeni anahtar + varsayilan deger (klasik menu benzeri)'; Type = 'Reg'; Path = "$root\CLSID\{x}\InprocServer32"; Name = ''; Value = ''; Kind = 'String'; RemoveKeyOnRevert = "$root\CLSID\{x}" }
  @{ Id = 't.custom'; Cat = 'Test'; Desc = 'Custom + Expand (adaptor benzeri)'; Type = 'Custom'; TargetDisplay = 'X'
     Expand = { param($b) foreach ($k in 'a','b') { $c = $b.Clone(); $c.Remove('Expand'); $c.Id = "t.custom.$k"; $c.Desc = "Custom [$k]"; $c.Data = @{ Key = $k }; $c } }
     Get  = { param($it) $v = $script:CustomStore[$it.Data.Key]; @{ Display = $v; Applied = ($v -eq 'X'); State = @{ V = $v } } }
     Set  = { param($it) $script:CustomStore[$it.Data.Key] = 'X' }
     Undo = { param($it, $b) $script:CustomStore[$it.Data.Key] = $b.V } }
)

$fail = 0
function Check($cond, $msg) { if ($cond) { Write-Host "  GECTI  $msg" -ForegroundColor Green } else { Write-Host "  KALDI  $msg" -ForegroundColor Red; $script:fail++ } }

Write-Host '--- Apply' -ForegroundColor Cyan
[void](Invoke-WinOptApply -Items $items -Prefix 'test' -NoRestorePoint)
$k = Get-ItemProperty "$root\Mevcut"
Check ($k.Deger -eq 'yeni') 'string uygulandi'
Check ($k.Sayi -eq 0) 'dword uygulandi'
Check ($k.YeniDeger -eq 1) 'yeni deger eklendi'
Check ((Get-Item "$root\CLSID\{x}\InprocServer32").GetValueNames() -contains '') 'varsayilan deger olustu'
Check ($script:CustomStore.a -eq 'X' -and $script:CustomStore.b -eq 'X') 'custom uygulandi'

Write-Host '--- Idempotency (ikinci Apply hicbir sey degistirmemeli)' -ForegroundColor Cyan
$before = (Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'test-journal-*.json').Count
Start-Sleep -Seconds 1
[void](Invoke-WinOptApply -Items $items -Prefix 'test' -NoRestorePoint)
Check ((Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'test-journal-*.json').Count -eq $before) 'bos journal birakilmadi'

Write-Host '--- Revert (katalog Expand edilmeden, handler + journal verisiyle)' -ForegroundColor Cyan
[void](Invoke-WinOptRevert -Items $items -Prefix 'test')
$k = Get-ItemProperty "$root\Mevcut"
Check ($k.Deger -eq 'eski') 'string geri geldi'
Check ($k.Sayi -eq 7 -and (Get-Item "$root\Mevcut").GetValueKind('Sayi') -eq 'DWord') 'dword tipiyle geri geldi'
Check (-not ($k.PSObject.Properties.Name -contains 'YeniDeger')) 'yeni deger silindi'
Check (-not (Test-Path "$root\CLSID\{x}")) 'olusturulan anahtar agaci silindi'
Check ($script:CustomStore.a -eq 'A0' -and $script:CustomStore.b -eq 'B0') 'custom geri alindi'
Check (@(Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'test-journal-*.json.reverted').Count -ge 1) 'journal .reverted olarak isaretlendi'

Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue
Get-ChildItem "$env:ProgramData\WinOpt" -Filter 'test-journal-*' | Remove-Item -Force
if ($fail -eq 0) { Write-Host "`nTUM TESTLER GECTI" -ForegroundColor Green } else { Write-Host "`n$fail TEST KALDI" -ForegroundColor Red; exit 1 }
