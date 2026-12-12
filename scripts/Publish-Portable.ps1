$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root ('artifacts\' + [guid]::NewGuid())
$folder = Join-Path $out 'WinOpt'
$zip = Join-Path $out 'WinOpt-win-x64.zip'
dotnet publish "$root\src\WinOpt.App\WinOpt.App.csproj" -c Release -r win-x64 -p:Platform=x64 --self-contained true -o $folder
if ($LASTEXITCODE -ne 0) { throw 'Publish failed' }
Get-Item "$folder\WinOpt.exe", "$folder\catalogs\apps\*.json" | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($folder, $zip)
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
"$hash  WinOpt-win-x64.zip" | Set-Content "$zip.sha256" -Encoding ascii
Write-Output $zip
