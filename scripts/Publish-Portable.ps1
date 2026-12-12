$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root ('artifacts\' + [guid]::NewGuid())
$folder = Join-Path $out 'WinOpt'
$zip = Join-Path $out 'WinOpt-win-x64.zip'
dotnet publish "$root\src\WinOpt.App\WinOpt.App.csproj" -c Release -r win-x64 -p:Platform=x64 --self-contained true -p:DebugType=None -p:DebugSymbols=false -p:PathMap="$root=/_/WinOpt" -o $folder
if ($LASTEXITCODE -ne 0) { throw 'Publish failed' }
# WinUI generates loose resources in the build output that publish can omit.
$app = Join-Path $root 'src\WinOpt.App'
$bin = Join-Path $app 'bin\x64\Release\net10.0-windows10.0.19041.0\win-x64'
Copy-Item "$bin\WinOpt.pri", "$bin\App.xbf", "$bin\MainWindow.xbf" -Destination $folder -Force
New-Item -ItemType Directory -Force "$folder\Pages" | Out-Null
foreach ($page in Get-ChildItem "$app\Pages" -Filter *.xaml) {
    Copy-Item "$bin\Pages\$($page.BaseName).xbf" -Destination "$folder\Pages" -Force
}
Get-Item "$folder\WinOpt.exe", "$folder\catalogs\performans.json", "$folder\Pages\OverviewPage.xbf" | Out-Null
Get-Item "$folder\Assets\WinOpt.ico", "$folder\Assets\WinOpt.png" | Out-Null
if (!(Test-Path "$folder\catalogs\apps\*.json")) { throw 'Missing application catalogs' }
New-Item -ItemType File -Path "$folder\register-command" -Force | Out-Null
foreach ($binary in 'WinOpt.exe','WinOpt.dll','WinOpt.Core.dll','WinOpt.pri') {
    $bytes = [IO.File]::ReadAllBytes((Join-Path $folder $binary))
    foreach ($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
        $content = $encoding.GetString($bytes)
        if ($content.Contains($env:USERPROFILE)) { throw "Local profile path found in $binary" }
    }
}
if (Test-Path "$folder\WinOpt*.pdb") { throw 'Debug symbols must not be included in the release' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($folder, $zip)
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
"$hash  WinOpt-win-x64.zip" | Set-Content "$zip.sha256" -Encoding ascii
Write-Output $zip
