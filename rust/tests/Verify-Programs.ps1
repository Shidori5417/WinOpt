# Compare Windows registry and Appx inventory without uninstalling any packages.
param([Parameter(Mandatory)][string]$Cli)
$bin=(Resolve-Path -LiteralPath $Cli).Path
$previous=[Console]::OutputEncoding
try {
[Console]::OutputEncoding=[Text.UTF8Encoding]::new()
$ErrorActionPreference='Stop'
$inventory=& $bin apps installed --json|ConvertFrom-Json
if($LASTEXITCODE -or $inventory.warnings.Count){throw "inventory incomplete"}
$ref=@{}
foreach($scope in 'user','machine'){
 foreach($view in 'Registry32','Registry64'){
  $hive=if($scope -eq 'user'){'CurrentUser'}else{'LocalMachine'}
  $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey($hive,$view)
  $parent=$base.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall')
  try{
  if(!$parent){continue}
  foreach($id in $parent.GetSubKeyNames()){
   $k=$parent.OpenSubKey($id)
   try{
    if(!$k -or [string]::IsNullOrWhiteSpace($k.GetValue('DisplayName')) -or $k.GetValue('SystemComponent') -eq 1 -or $null -ne $k.GetValue('ParentKeyName') -or $k.GetValue('ReleaseType') -in 'Update','Security Update','Hotfix'){continue}
    $kind=if($k.GetValue('WindowsInstaller') -eq 1){'MSI'}else{'Win32'}
    $ref["$scope|$kind|$id"]=[long]$k.GetValue('EstimatedSize',0)*1024
   }finally{if($k){$k.Dispose()}}
  }
  }finally{if($parent){$parent.Dispose()};$base.Dispose()}
 }
}
foreach($app in Get-AppxPackage -PackageTypeFilter Main){$ref["user|Store|$($app.PackageFamilyName)"]=0}
$ids=@{}
foreach($row in $inventory.items){
 $key="$($row.scope)|$($row.kind)|$($row.key)"
 if(!$ref.ContainsKey($key) -or $ref[$key] -ne $row.bytes){throw "inventory mismatch"}
 if($ids[$row.id]){throw 'duplicate ID'}
 $ids[$row.id]=$true
 $ref.Remove($key)
}
if($ref.Count){throw 'missing entries'}
$inventory.items|Group-Object kind|Select-Object Name,Count
"verified sizes and keys=$($ids.Count)"
$sample=$inventory.items|Where-Object removable|Select-Object -First 1
if(!$sample){Write-Output "No removable program for preview";return}
$summary=& $bin apps remove-installed $sample.id --dry-run
if($LASTEXITCODE -or !($summary -like "*Geri alma*")){throw "preview failure"}
$post=& $bin apps installed --json|ConvertFrom-Json
if(Compare-Object $inventory.items.id $post.items.id){throw 'inventory changed after dry-run'}
"preview left all IDs unchanged"
}finally{
 [Console]::OutputEncoding=$previous
}
