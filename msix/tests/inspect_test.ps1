using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression

$runfiles = [Runfiles]::Create()
$sha = [System.Security.Cryptography.SHA256]::Create()
$failures = [System.Collections.Generic.List[string]]::new()
$machines = @{ 0x8664 = 'x64'; 0xaa64 = 'arm64' }

function Find-Runfile {
    param([string]$Paths, [string]$Suffix)
    foreach ($path in ($Paths -split ' ')) {
        if ($path.EndsWith($Suffix)) {
            return $runfiles.Rlocation($path)
        }
    }
    throw "no $Suffix among $Paths"
}

function Assert-That {
    param([bool]$Condition, [string]$What)
    if (-not $Condition) {
        $failures.Add($What)
    }
}

function Assert-Equal {
    param($Expected, $Actual, [string]$What)
    if ("$Expected" -cne "$Actual") {
        $failures.Add("${What}: expected '$Expected', got '$Actual'")
    }
}

function Read-Entry {
    param($Entry)
    $stream = $Entry.Open()
    $buffer = [System.IO.MemoryStream]::new()
    try {
        $stream.CopyTo($buffer)
    }
    finally {
        $stream.Dispose()
    }
    return , $buffer.ToArray()
}

function Get-Sha {
    param([byte[]]$Bytes)
    return [System.Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
}

function Get-Machine {
    param([byte[]]$Bytes)
    $offset = [System.BitConverter]::ToInt32($Bytes, 0x3c)
    $machine = [int][System.BitConverter]::ToUInt16($Bytes, $offset + 4)
    if ($machines.ContainsKey($machine)) {
        return $machines[$machine]
    }
    return ('0x{0:x4}' -f $machine)
}

function Test-Package {
    param([string]$Label, [string]$Paths, [string]$Arch)
    $package = Find-Runfile -Paths $Paths -Suffix '.msix'
    $identity = Get-Content -LiteralPath (Find-Runfile -Paths $Paths -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
    Assert-Equal -Expected $Arch -Actual $identity.arch -What "$Label identity arch"
    Assert-Equal -Expected "$($identity.name)_$($identity.version)_$($Arch)__$($identity.publisher_id)" -Actual $identity.package_full_name -What "$Label package full name"
    Assert-Equal -Expected ([System.Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData([System.IO.File]::ReadAllBytes($package))).ToLowerInvariant()) -Actual $identity.package_sha256 -What "$Label package sha256"

    $zip = [System.IO.Compression.ZipFile]::OpenRead($package)
    try {
        $entries = @{}
        foreach ($entry in $zip.Entries) {
            $entries[$entry.FullName] = Read-Entry -Entry $entry
        }
    }
    finally {
        $zip.Dispose()
    }
    $expected = @($identity.files.Keys) + @('AppxBlockMap.xml', '[Content_Types].xml') | Sort-Object
    Assert-Equal -Expected ($expected -join ',') -Actual (@($entries.Keys | Sort-Object) -join ',') -What "$Label entries"
    Assert-That -Condition (-not $entries.ContainsKey('AppxSignature.p7x')) -What "$Label is signed"
    foreach ($name in $identity.files.Keys) {
        if ($entries.ContainsKey($name)) {
            Assert-Equal -Expected $identity.files[$name] -Actual (Get-Sha -Bytes $entries[$name]) -What "$Label $name sha256"
        }
    }
    foreach ($name in $identity.machines.Keys) {
        Assert-Equal -Expected $Arch -Actual $identity.machines[$name] -What "$Label identity machine of $name"
        Assert-Equal -Expected $Arch -Actual (Get-Machine -Bytes $entries[$name]) -What "$Label PE machine of $name"
    }
    Assert-Equal -Expected "$($identity.executable) greet.dll" -Actual (@($identity.machines.Keys) -join ' ') -What "$Label PE files"

    [xml]$manifest = [System.Text.Encoding]::UTF8.GetString($entries['AppxManifest.xml'])
    $ns = [System.Xml.XmlNamespaceManager]::new($manifest.NameTable)
    $ns.AddNamespace('m', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10')
    $ns.AddNamespace('b', 'http://schemas.microsoft.com/appx/2010/blockmap')
    $node = $manifest.SelectSingleNode('/m:Package/m:Identity', $ns)
    Assert-Equal -Expected $identity.name -Actual $node.GetAttribute('Name') -What "$Label manifest name"
    Assert-Equal -Expected $identity.publisher -Actual $node.GetAttribute('Publisher') -What "$Label manifest publisher"
    Assert-Equal -Expected $identity.version -Actual $node.GetAttribute('Version') -What "$Label manifest version"
    Assert-Equal -Expected $Arch -Actual $node.GetAttribute('ProcessorArchitecture') -What "$Label manifest arch"
    $application = $manifest.SelectSingleNode('/m:Package/m:Applications/m:Application', $ns)
    Assert-Equal -Expected $identity.executable -Actual $application.GetAttribute('Executable') -What "$Label manifest executable"
    Assert-Equal -Expected $identity.application_id -Actual $application.GetAttribute('Id') -What "$Label manifest application id"

    [xml]$blockmap = [System.Text.Encoding]::UTF8.GetString($entries['AppxBlockMap.xml'])
    Assert-Equal -Expected 'http://www.w3.org/2001/04/xmlenc#sha256' -Actual $blockmap.DocumentElement.GetAttribute('HashMethod') -What "$Label block map hash method"
    $mapped = @()
    foreach ($file in $blockmap.SelectNodes('/b:BlockMap/b:File', $ns)) {
        $name = $file.GetAttribute('Name') -replace '\\', '/'
        $mapped += $name
        $bytes = $entries[$name]
        Assert-Equal -Expected $bytes.Length -Actual $file.GetAttribute('Size') -What "$Label block map size of $name"
        $blocks = @($file.SelectNodes('b:Block', $ns))
        Assert-Equal -Expected ([Math]::Max(1, [Math]::Ceiling($bytes.Length / 65536))) -Actual $blocks.Count -What "$Label block count of $name"
        for ($i = 0; $i -lt $blocks.Count; $i++) {
            $length = [Math]::Min(65536, $bytes.Length - $i * 65536)
            $hash = $sha.ComputeHash($bytes, $i * 65536, $length)
            Assert-Equal -Expected ([System.Convert]::ToBase64String($hash)) -Actual $blocks[$i].GetAttribute('Hash') -What "$Label block $i hash of $name"
        }
    }
    Assert-Equal -Expected (@($identity.files.Keys | Sort-Object) -join ',') -Actual (@($mapped | Sort-Object) -join ',') -What "$Label block map files"
    return $entries
}

$x64 = Test-Package -Label 'x64' -Paths $env:DX_MSIX_X64 -Arch 'x64'
$arm64 = Test-Package -Label 'arm64' -Paths $env:DX_MSIX_ARM64 -Arch 'arm64'
$probe = Test-Package -Label 'probe' -Paths $env:DX_MSIX_PROBE -Arch 'x64'

function Test-Substring {
    param([byte[]]$Bytes, [string]$Text)
    return [System.Text.Encoding]::Latin1.GetString($Bytes).Contains($Text)
}
Assert-That -Condition (Test-Substring -Bytes $x64['dxmsix.exe'] -Text 'probe=off') -What 'default executable does not print probe=off'
Assert-That -Condition (-not (Test-Substring -Bytes $x64['dxmsix.exe'] -Text 'probe=on')) -What 'default executable prints probe=on'
Assert-That -Condition (Test-Substring -Bytes $probe['dxmsix.exe'] -Text 'probe=on') -What 'probe executable does not print probe=on'
Assert-That -Condition (-not (Test-Substring -Bytes $probe['dxmsix.exe'] -Text 'probe=off')) -What 'probe executable prints probe=off'
Assert-Equal -Expected (Get-Sha -Bytes $x64['share/greeting.txt']) -Actual (Get-Sha -Bytes $arm64['share/greeting.txt']) -What 'resource differs between cells'

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { [Console]::Error.WriteLine("FAIL: $_") }
    [Environment]::Exit(1)
}
Write-Output 'inspect_test: all checks passed'
