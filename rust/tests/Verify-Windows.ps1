<#
Checks installed drivers against CIM, services and the active adapter against the
same .NET APIs used by WinOpt 1.0.3. No settings are changed. The JSON export
is confined to a unique temporary folder and removed after the comparison.
#>
param([Parameter(Mandatory)][string] $Cli)
$ErrorActionPreference = 'Stop'
$Cli = (Resolve-Path -LiteralPath $Cli).Path
$oldEncoding = [Console]::OutputEncoding
$oldLocal = $env:LOCALAPPDATA
$temp = Join-Path ([IO.Path]::GetTempPath()) ('WinOpt-test-' + [guid]::NewGuid())
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new()
    $expectedDrivers = @(Get-CimInstance Win32_PnPSignedDriver |
        Where-Object { -not [string]::IsNullOrWhiteSpace($_.DeviceName) } |
        Sort-Object -Property DeviceName,DeviceClass,DriverProviderName,DriverVersion,DriverDate,InfName,IsSigned -CaseSensitive -Unique)
    $json = & $Cli drivers --json
    if ($LASTEXITCODE) { throw 'Driver inventory failed.' }
    $drivers = ConvertFrom-Json -InputObject $json
    $expectedPackages = @($expectedDrivers.InfName | Where-Object { $_ -match '^oem[0-9]+\.inf$' } | Sort-Object -Unique)
    $packages = @($drivers.inf | Where-Object { $_ -match '^oem[0-9]+\.inf$' } | Sort-Object -Unique)
    if ($expectedDrivers.Count -ne $drivers.Count -or ($expectedPackages -join ',') -ne ($packages -join ',')) {
        throw 'Driver count or OEM packages differ.'
    }
    Write-Output "Drivers=$($drivers.Count) OEM packages=$($packages.Count) match CIM."
    Add-Type -AssemblyName System.ServiceProcess
    $inventory = @(& $Cli services --details)
    if ($LASTEXITCODE) { throw 'Service inventory failed.' }
    $serviceNames = @{}
    $checked = 0
    $restricted = 0
    foreach ($line in $inventory) {
        if ($line -match '^(\S.*?)\s+•') {
            $id = $Matches[1].Trim()
            $serviceNames[$id] = $true
        }
        if ($line -notmatch 'Bu servise bağlı olanlar\s+(.+)$') { continue }
        $reported = $Matches[1].Trim()
        $service = [System.ServiceProcess.ServiceController]::new($id)
        $dependents = @()
        try {
            try { $dependents = $service.get_DependentServices() }
            catch {
                if ($reported -ne 'Okunamadı') { throw }
                $restricted++
                continue
            }
            $expected = @($dependents | ForEach-Object ServiceName | Sort-Object) -join ','
            $actual = @($reported -split ', ' | Where-Object { $_ -ne 'Yok' } | Sort-Object) -join ','
            if ($expected -ne $actual) { throw "Service dependencies differ for $id." }
            $checked++
        } finally {
            foreach ($child in $dependents) { $child.Dispose() }
            $service.Dispose()
        }
    }
    $reference = [System.ServiceProcess.ServiceController]::GetServices()
    try {
        if ($reference.Count -ne $serviceNames.Count -or $reference.Count -ne ($checked + $restricted) -or
            @($reference | Where-Object { !$serviceNames.ContainsKey($_.ServiceName) }).Count) {
            throw 'Service inventory differs. Check for newly created or removed services.'
        }
    } finally {
        foreach ($entry in $reference) { $entry.Dispose() }
    }
    Write-Output "Service inventory matches. Dependencies checked=$checked unavailable in both=$restricted"
    $env:LOCALAPPDATA = $temp
    & $Cli traffic --save | Out-Null
    if ($LASTEXITCODE) { throw 'An active IP adapter is required to validate the snapshot.' }
    $dir = Join-Path $temp 'WinOpt'
    $files = @(Get-ChildItem -LiteralPath $dir -Filter 'WinOpt-network-*.json' -File)
    if ($files.Count -ne 1) { throw 'Expected one network snapshot.' }
    $config = Get-Content -LiteralPath $files[0].FullName -Encoding utf8 -Raw | ConvertFrom-Json
    $adapter = [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() |
        Where-Object Name -eq $config.Name | Select-Object -First 1
    if (!$adapter) { throw 'No matching adapter.' }
    $properties = $adapter.GetIPProperties()
    $withPrefix = $null -ne [Net.NetworkInformation.UnicastIPAddressInformation].GetProperty('PrefixLength')
    $addresses = foreach ($ip in $properties.UnicastAddresses) {
        if ($withPrefix) { "$($ip.Address)/$($ip.PrefixLength)" } else { $ip.Address.ToString() }
    }
    $recorded = if ($withPrefix) { $config.Addresses } else { $config.Addresses -replace '/\d+$','' }
    $checks = @{
        Model = $config.Model -eq $adapter.Description
        Type = $config.Type -eq $adapter.NetworkInterfaceType.ToString()
        Connected = $config.Connected -eq ($adapter.OperationalStatus -eq 'Up')
        LinkMbps = $config.LinkMbps -eq [Math]::Floor($adapter.Speed/1000000)
        Gateways = (($config.Gateways | Sort-Object) -join ',') -eq (($properties.GatewayAddresses | ForEach-Object { $_.Address.ToString() } | Sort-Object) -join ',')
        Dns = (($config.Dns | Sort-Object) -join ',') -eq (($properties.DnsAddresses | ForEach-Object { $_.ToString() } | Sort-Object) -join ',')
        Addresses = (($recorded | Sort-Object) -join ',') -eq (($addresses | Sort-Object) -join ',')
    }
    foreach ($field in $checks.Keys) {
        if (!$checks[$field]) { throw "Adapter field differs: $field." }
    }
    Write-Output "Adapter matches. Prefix verification supported=$withPrefix"
} finally {
    $env:LOCALAPPDATA = $oldLocal
    [Console]::OutputEncoding = $oldEncoding
    if (Test-Path -LiteralPath $temp -PathType Container) {
        $dir = Join-Path $temp 'WinOpt'
        if (Test-Path -LiteralPath $dir -PathType Container) {
            Get-ChildItem -LiteralPath $dir -Filter 'WinOpt-network-*.json' -File |
                ForEach-Object { Remove-Item -LiteralPath $_.FullName }
            [IO.Directory]::Delete($dir, $false)
        }
        [IO.Directory]::Delete($temp, $false)
    }
}
