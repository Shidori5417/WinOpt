# Read-only comparison against an existing .NET build. No winget inventory or system edits.
param(
    [Parameter(Mandatory)][string] $Cli,
    [Parameter(Mandatory)][string] $LegacyDll,
    [string] $Dotnet = 'dotnet'
)
$ErrorActionPreference = 'Stop'
$Cli = (Resolve-Path -LiteralPath $Cli).Path
$LegacyDll = (Resolve-Path -LiteralPath $LegacyDll).Path
$previous = [Console]::OutputEncoding
function Compare-WinOptCatalog {
    param([string[]] $CommandArgs, [string[]] $ExpectedApps)
    $legacy = @(& $Dotnet $LegacyDll @CommandArgs)
    if ($LASTEXITCODE) { throw "Legacy failed $CommandArgs" }
    $native = @(& $Cli @CommandArgs)
    if ($LASTEXITCODE) { throw "Rust failed $CommandArgs" }
    if ($ExpectedApps) {
        foreach ($lines in @($legacy,$native)) {
            $ids = @($lines | ForEach-Object {
                if ($_ -match '^\s+([\w.-]+)\s+') { $Matches[1] }
            })
            if ($ids.Count -ne $ExpectedApps.Count -or (Compare-Object $ExpectedApps $ids -CaseSensitive)) {
                throw "Application IDs differ for $CommandArgs"
            }
        }
    } elseif (($legacy -join "`n") -cne ($native -join "`n")) {
        throw "Catalog output differs for $CommandArgs"
    }
    Write-Output "Matched $CommandArgs"
}
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new()
    $root = (Resolve-Path "$PSScriptRoot\..\..\catalogs").Path
    Compare-WinOptCatalog -CommandArgs 'validate'
    Compare-WinOptCatalog -CommandArgs 'list'
    foreach ($file in Get-ChildItem -LiteralPath $root -Filter '*.json' -File) {
        $catalog = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
        Compare-WinOptCatalog -CommandArgs 'list','--catalog',$catalog.id
    }
    Compare-WinOptCatalog -CommandArgs 'debloat','--profiles'
    $apps = Get-Content -LiteralPath "$root\apps\uygulamalar.json" -Raw -Encoding UTF8 | ConvertFrom-Json
    Compare-WinOptCatalog -CommandArgs 'apps','list','--no-status' -ExpectedApps $apps.apps.id
    foreach ($preset in $apps.presets) {
        Compare-WinOptCatalog -CommandArgs 'apps','list','--no-status','--preset',$preset.id -ExpectedApps $preset.apps
    }
    foreach ($category in $apps.apps | Group-Object category) {
        Compare-WinOptCatalog -CommandArgs 'apps','list','--no-status','--category',$category.Name -ExpectedApps $category.Group.id
    }
    Write-Output "Applications=$($apps.apps.Count) presets=$($apps.presets.Count)"
} finally {
    [Console]::OutputEncoding = $previous
}
