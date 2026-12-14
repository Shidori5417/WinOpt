# Read-only reference for the ignored Windows integration test.
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
Import-Module "$PSHOME\Modules\Appx\Appx.psd1" -ErrorAction Stop
function Test-Removable($p) {
    ($p.NonRemovable -eq $false -and $p.IsFramework -eq $false -and
        $p.IsResourcePackage -eq $false -and $p.IsDevelopmentMode -eq $false -and
        $p.IsPartiallyStaged -eq $false -and $p.SignatureKind -eq 'Store' -and $p.Status -eq 'Ok')
}
$packages=@(Appx\Get-AppxPackage -PackageTypeFilter Main)

$rows=@(foreach($p in $packages){
    [pscustomobject]@{
        Family=$p.PackageFamilyName
        FullName=$p.PackageFullName
        Version="$($p.Version)"
        Removable=(Test-Removable $p)
    }
})
ConvertTo-Json -InputObject $rows -Compress
