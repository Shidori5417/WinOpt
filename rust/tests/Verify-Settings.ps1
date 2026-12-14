# Test only. Both engines read live settings and save snapshots in a private
# temporary directory. No restore command is executed.
param(
    [Parameter(Mandatory)][string] $Cli,
    [Parameter(Mandatory)][string] $Core,
    [string] $Dotnet = 'dotnet'
)
$ErrorActionPreference='Stop'
$Cli=(Resolve-Path -LiteralPath $Cli).Path
$lib=[Security.SecurityElement]::Escape((Resolve-Path -LiteralPath $Core).Path)
$catalogs=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\catalogs").Path
$tempRoot=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$testPath=Join-Path $tempRoot ("WinOpt-backup-test-"+[guid]::NewGuid())
$dir=(New-Item -ItemType Directory -Path $testPath).FullName
try {
@"
<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0-windows</TargetFramework><NuGetAudit>false</NuGetAudit></PropertyGroup>
<ItemGroup><Reference Include="WinOpt.Core"><HintPath>$lib</HintPath></Reference></ItemGroup>
</Project>
"@|Set-Content "$dir\check.csproj" -Encoding utf8
@'
using System;
using WinOpt.Core.Catalog;
using WinOpt.Core.Engine;
var catalog=CatalogLoader.LoadDirectory(args[0],HandlerRegistry.CreateDefault());
if(!catalog.Ok) throw new Exception(string.Join(" ",catalog.Errors));
var settings=new SettingsBackup(catalog.AllTweaks,new SystemContext(),args[1]);
if (args[2]=="save") Console.WriteLine("legacy count="+settings.Save().Values.Count);
else {
var items=settings.Read();
if(items.Length!=1)throw new Exception("count");
if(settings.Diff(items[0]).Length!=0 || items[0].Values.Count!=int.Parse(args[3])) throw new Exception("Rust snapshot differs");
}
'@ |Set-Content "$dir\Program.cs" -Encoding utf8
    & $Dotnet build "$dir\check.csproj" -v:q
    if ($LASTEXITCODE) { throw 'Test harness build failed.' }
    $app="$dir\bin\Debug\net10.0-windows\check.dll"
    & $Dotnet $app $catalogs "$dir\old" save
    if ($LASTEXITCODE) { throw 'Legacy backup failed.' }
    $old=(Get-ChildItem -LiteralPath "$dir\old" -Filter *.json).FullName
    $json=& $Cli profiles diff $old --json
    if ($LASTEXITCODE) { throw 'Rust comparison failed.' }
    $diff=ConvertFrom-Json -InputObject $json
    if ($diff.total -le 0 -or $diff.changes.Count -ne 0) { throw 'Legacy snapshot differs.' }
    $new=New-Item -ItemType Directory -Path "$dir\new"
    & $Cli profiles backup "$new\snapshot.json"
    if ($LASTEXITCODE) { throw 'Rust backup failed.' }
    & $Dotnet $app $catalogs $new.FullName read $diff.total
    if ($LASTEXITCODE) { throw 'Legacy comparison failed.' }
    Write-Output "Both directions matched for $($diff.total) settings."
} finally {
    $resolved=(Resolve-Path -LiteralPath $dir).Path
    if ($resolved -eq $testPath -and $resolved.StartsWith($tempRoot,[StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
