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
$project = [xml](Get-Content -LiteralPath "$app\WinOpt.App.csproj" -Raw -Encoding UTF8)
$version = [version]$project.Project.PropertyGroup.Version
$fileVersion = (Get-Item "$folder\WinOpt.exe").VersionInfo
if ("$($fileVersion.FileMajorPart).$($fileVersion.FileMinorPart).$($fileVersion.FileBuildPart)" -ne $version.ToString()) {
    throw 'Published executable does not match the project version'
}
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
if ((Get-Item $zip).Length -gt 256MB) { throw 'ZIP exceeds the updater download limit' }
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    if ($archive.Entries.Count -gt 4096 -or ($archive.Entries | Measure-Object Length -Sum).Sum -gt 1GB) {
        throw 'ZIP exceeds the updater extraction limits'
    }
    $entries = @{}
    foreach ($entry in $archive.Entries) {
        $name = $entry.FullName.Replace('\','/')
        if ($entries.ContainsKey($name)) { throw "Duplicate package entry: $name" }
        $entries[$name] = $entry
    }
    $required = @('WinOpt.exe','WinOpt.dll','WinOpt.Core.dll','WinOpt.pri','App.xbf','MainWindow.xbf',
        'Assets/WinOpt.ico','Assets/WinOpt.png','coreclr.dll','Microsoft.ui.xaml.dll',
        'LibreHardwareMonitorLib.dll','Licenses/LibreHardwareMonitor/LICENSE.txt',
        'Licenses/LibreHardwareMonitor/SOURCE.txt','Licenses/LibreHardwareMonitor/THIRD-PARTY-NOTICES.txt')
    foreach ($page in Get-ChildItem "$app\Pages" -Filter *.xaml) {
        $required += "Pages/$($page.BaseName).xbf"
    }
    foreach ($catalog in Get-ChildItem "$root\catalogs" -Filter *.json -Recurse) {
        $path = $catalog.FullName.Substring($root.Length + 1).Replace('\','/')
        $required += $path
        if (!$entries.ContainsKey($path)) { throw "Missing catalog: $path" }
        $stream = $entries[$path].Open()
        try {
            if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $catalog.FullName).Hash) {
                throw "Catalog differs from source: $path"
            }
        } finally { $stream.Dispose() }
    }
    foreach ($path in $required) {
        if ($entries[$path].Length -le 0) { throw "Missing or empty file: $path" }
    }
    if (!$entries.ContainsKey('register-command')) { throw 'Missing command registration marker' }
} finally { $archive.Dispose() }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash
"$hash  WinOpt-win-x64.zip" | Set-Content "$zip.sha256" -Encoding ascii
Write-Output $zip
