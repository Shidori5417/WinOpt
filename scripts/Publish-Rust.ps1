param([string] $TargetDir)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$manifest = Join-Path $root 'rust\Cargo.toml'
$target = if ($TargetDir) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
} else { Join-Path $root 'rust\target' }
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
    $env:Path = "$HOME\.cargo\bin;$env:Path"
}
# Cargo emits absolute build paths in panic locations by default.
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$root=/winopt" + [char]31 + "--remap-path-prefix=$HOME=/build"
    if ($env:USERPROFILE -and $env:USERPROFILE -ne $HOME) {
        $env:CARGO_ENCODED_RUSTFLAGS += [char]31 + "--remap-path-prefix=$($env:USERPROFILE)=/userprofile"
    }
    if ($TargetDir) {
        $env:CARGO_ENCODED_RUSTFLAGS += [char]31 + "--remap-path-prefix=$target=/target"
    }
    $buildFlags = $env:CARGO_ENCODED_RUSTFLAGS
    cargo build --manifest-path $manifest --target-dir $target --no-default-features --bins --locked --release
    if ($LASTEXITCODE) { throw 'Rust build failed' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
}
$out = Join-Path $root ('artifacts\' + [guid]::NewGuid())
$folder = Join-Path $out 'WinOpt'
New-Item -ItemType Directory $folder | Out-Null
$version = (Select-String -Path $manifest -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
[IO.File]::WriteAllText("$folder\rust-version",$version)
Copy-Item "$target\release\winopt.exe","$target\release\winopt-cli.exe" -Destination $folder
New-Item -ItemType Directory "$folder\catalogs\apps","$folder\licenses\PawnIO" | Out-Null
foreach ($name in 'ag','gaming','gizlilik','guc','kisisellestirme','performans') {
    Copy-Item -LiteralPath "$root\catalogs\$name.json" -Destination "$folder\catalogs"
}
Copy-Item -LiteralPath "$root\catalogs\apps\uygulamalar.json" -Destination "$folder\catalogs\apps"
Copy-Item "$root\rust\winopt.cmd" -Destination $folder
Copy-Item "$root\rust\assets\WinOpt.ico" -Destination $folder
foreach ($name in 'COPYING','IntelMSR-source.zip','IntelMSR.bin','NOTICE.txt') {
    Copy-Item -LiteralPath "$root\rust\licenses\PawnIO\$name" -Destination "$folder\licenses\PawnIO"
}
foreach ($exe in Get-ChildItem "$folder\*.exe") {
    $info = $exe.VersionInfo
    if ($info.OriginalFilename -ne $exe.Name -or $info.ProductName -ne 'WinOpt Rust' -or
        $info.ProductVersion -ne $version -or $info.FileVersion -ne $version) {
        throw "Missing or incorrect Rust version metadata: $exe"
    }
    $bytes = [IO.File]::ReadAllBytes($exe.FullName)
    # Check PE32+ x64 and the CLR data directory (entry 14) before packaging.
    $pe = [BitConverter]::ToInt32($bytes, 60)
    if ($pe -lt 64 -or $pe -gt $bytes.Length - 256 -or
        [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664 -or
        [BitConverter]::ToUInt16($bytes,$pe+24) -ne 0x20b -or
        [BitConverter]::ToUInt32($bytes,$pe+132) -lt 15 -or
        [BitConverter]::ToUInt64($bytes,$pe+248) -ne 0) {
        throw "Expected a native x64 executable: $exe"
    }
    foreach ($enc in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
        $text = $enc.GetString($bytes)
        if ($env:USERPROFILE -and $text.IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "Local profile path found in $exe"
        }
        foreach ($marker in 'WINOPT_VISUAL_TEST','WINOPT_TEST_') {
            if ($text.Contains($marker)) {throw "Visual test harness marker $marker found in production $exe"}
        }
    }
}
# Keep the explicit winopt.cmd compatibility launcher. Neither binary calls it.
$launcher = Join-Path $folder 'winopt.cmd'
if ((Get-FileHash -LiteralPath $launcher).Hash -ne (Get-FileHash -LiteralPath "$root\rust\winopt.cmd").Hash) {
    throw 'Unexpected compatibility launcher'
}
if (Get-ChildItem -LiteralPath $folder -File -Recurse | Where-Object {
    ($_.FullName -ne $launcher -and $_.Extension -in '.ps1','.psm1','.cs','.csproj','.cmd','.bat') -or
    $_.Name -match '\.(deps|runtimeconfig)\.json$'
}) { throw 'Runtime scripts or managed project files found in Rust package' }
foreach ($cmd in 'validate','apps validate','debloat --profiles','list --catalog gaming') {
    $arguments = $cmd.Split(' ')
    & "$folder\winopt-cli.exe" @arguments | Out-Null
    if ($LASTEXITCODE) {throw "Failed portable smoke test $cmd"}
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = Join-Path $out 'WinOpt-Rust-win-x64.zip'
[IO.Compression.ZipFile]::CreateFromDirectory($folder,$zip)
((Get-FileHash $zip -Algorithm SHA256).Hash + '  ' + (Split-Path $zip -Leaf)) | Set-Content "$zip.sha256" -Encoding ASCII
# Embed the exact portable archive. Keep the installer outside the updater ZIP.
$oldPayload = $env:WINOPT_SETUP_ZIP
try {
    $env:WINOPT_SETUP_ZIP = $zip
    $env:CARGO_ENCODED_RUSTFLAGS = $buildFlags
    cargo build --manifest-path $manifest --target-dir $target --locked --release --features installer --bin winopt-setup
    if ($LASTEXITCODE) { throw 'Installer build failed' }
} finally {
    $env:WINOPT_SETUP_ZIP = $oldPayload
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
}
$setup = Join-Path $out 'WinOpt-Setup.exe'
Copy-Item -LiteralPath "$target\release\winopt-setup.exe" -Destination $setup
$info = (Get-Item -LiteralPath $setup).VersionInfo
if ($info.ProductVersion -ne $version -or $info.FileVersion -ne $version -or
    $info.OriginalFilename -ne 'winopt-setup.exe' -or $info.ProductName -ne 'WinOpt Rust') {
    throw 'Incorrect setup metadata'
}
$probe = Start-Process -FilePath $setup -ArgumentList @('--verify-against', ('"' + $zip + '"')) -WindowStyle Hidden -Wait -PassThru
if ($probe.ExitCode -ne 0) { throw 'Embedded package verification failed' }
((Get-FileHash $setup -Algorithm SHA256).Hash + '  WinOpt-Setup.exe') | Set-Content "$setup.sha256" -Encoding ASCII
Write-Output $zip
