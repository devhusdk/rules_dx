using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$runfiles = [Runfiles]::Create()
$case = $env:DX_INSTALL_CASE
$failures = [System.Collections.Generic.List[string]]::new()
$windowsPowerShell = Join-Path ([Environment]::GetFolderPath('System')) 'WindowsPowerShell\v1.0\powershell.exe'
$windowsModules = Join-Path ([Environment]::GetFolderPath('System')) 'WindowsPowerShell\v1.0\Modules'
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$userProfile = (Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid").ProfileImagePath
$aliases = Join-Path $userProfile 'AppData\Local\Microsoft\WindowsApps'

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

function Invoke-Process {
    param([string]$File, [string[]]$Arguments, [hashtable]$Environment = @{})
    $start = [System.Diagnostics.ProcessStartInfo]::new($File)
    foreach ($argument in $Arguments) {
        $start.ArgumentList.Add($argument)
    }
    foreach ($name in $Environment.Keys) {
        $start.Environment[$name] = $Environment[$name]
    }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($start)
    $errors = $process.StandardError.ReadToEndAsync()
    $output = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    return [pscustomobject]@{ Exit = $process.ExitCode; Output = $output; Stderr = $errors.Result }
}

function Invoke-WindowsPowerShell {
    param([string]$Command)
    return Invoke-Process -File $windowsPowerShell -Arguments @('-NoLogo', '-NoProfile', '-NonInteractive', '-Command', "Import-Module Appx; $Command") -Environment @{ PSModulePath = $windowsModules }
}

function Invoke-Appx {
    param([string]$Command)
    $result = Invoke-WindowsPowerShell -Command "`$ErrorActionPreference = 'Stop'; $Command"
    if ($result.Exit -ne 0) {
        throw "Windows PowerShell failed ($($result.Exit)) running: $Command`n$($result.Stderr)"
    }
    return $result.Output
}

function Get-ClearCommand {
    param([string]$Name)
    return "Get-AppxPackage -Name '$Name' | Remove-AppxPackage"
}

function Test-Install {
    param([string]$Label, [string]$Paths, [scriptblock]$Check)
    $package = Find-Runfile -Paths $Paths -Suffix '.msix'
    $identity = Get-Content -LiteralPath (Find-Runfile -Paths $Paths -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
    $layout = Join-Path $env:TEST_TMPDIR $Label
    [System.IO.Compression.ZipFile]::ExtractToDirectory($package, $layout)
    $clear = Get-ClearCommand -Name $identity.name
    try {
        $installed = Invoke-Appx -Command "$clear; Add-AppxPackage -Register '$layout\AppxManifest.xml' | Out-Null; Get-AppxPackage -Name '$($identity.name)' | Select-Object PackageFullName, PackageFamilyName, PublisherId, Publisher, Version, Architecture, SignatureKind | ConvertTo-Json" | ConvertFrom-Json
        Assert-Equal -Expected $identity.package_full_name -Actual $installed.PackageFullName -What "$Label installed full name"
        Assert-Equal -Expected $identity.package_family_name -Actual $installed.PackageFamilyName -What "$Label installed family name"
        Assert-Equal -Expected $identity.publisher_id -Actual $installed.PublisherId -What "$Label installed publisher id"
        Assert-Equal -Expected $identity.publisher -Actual $installed.Publisher -What "$Label installed publisher"
        Assert-Equal -Expected $identity.version -Actual $installed.Version -What "$Label installed version"
        $run = Invoke-Process -File (Join-Path $aliases $identity.alias) -Arguments @()
        & $Check $identity $run
    }
    finally {
        $left = Invoke-Appx -Command "$clear; @(Get-AppxPackage -Name '$($identity.name)').Count"
    }
    Assert-Equal -Expected '0' -Actual $left.Trim() -What "$Label is still installed"
    Assert-That -Condition (-not (Test-Path -LiteralPath (Join-Path $aliases $identity.alias))) -What "$Label alias is still present"
}

$developerMode = Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -Name AllowDevelopmentWithoutDevLicense -ErrorAction SilentlyContinue
if ($null -eq $developerMode -or $developerMode.AllowDevelopmentWithoutDevLicense -ne 1) {
    [Console]::Error.WriteLine('install_test: turn on Windows Developer Mode; it registers unsigned packages')
    [Environment]::Exit(1)
}

if ($case -eq 'x64') {
    Test-Install -Label 'x64' -Paths $env:DX_MSIX_X64 -Check {
        param($Identity, $Run)
        Assert-Equal -Expected 0 -Actual $Run.Exit -What "x64 exit ($($Run.Stderr))"
        $expected = "resource=hello from the packaged resource`nlibrary=greeting from greet.dll`npackage=$($Identity.package_full_name)`nprobe=off"
        Assert-Equal -Expected $expected -Actual ($Run.Output.Trim() -replace "`r", '') -What 'x64 output'
    }
}

if ($case -eq 'probe') {
    Test-Install -Label 'probe' -Paths $env:DX_MSIX_PROBE -Check {
        param($Identity, $Run)
        Assert-Equal -Expected 0 -Actual $Run.Exit -What "probe exit ($($Run.Stderr))"
        Assert-That -Condition ($Run.Output.Contains("package=$($Identity.package_full_name)")) -What "probe output: $($Run.Output)"
        Assert-That -Condition ($Run.Output.Contains('probe=on')) -What "probe output: $($Run.Output)"
    }
}

if ($case -eq 'noresource') {
    Test-Install -Label 'noresource' -Paths $env:DX_MSIX_NORESOURCE -Check {
        param($Identity, $Run)
        Assert-That -Condition ([bool]$Identity.package_full_name) -What 'noresource package has no identity'
        Assert-Equal -Expected 3 -Actual $Run.Exit -What 'missing resource exit'
        Assert-That -Condition ($Run.Stderr.Contains('dxmsix: missing resource')) -What "missing resource stderr: $($Run.Stderr)"
    }
}

if ($case -eq 'untrusted') {
    $identity = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_X64 -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
    $rsa = [System.Security.Cryptography.RSA]::Create(2048)
    $request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new(
        $identity.publisher, $rsa, [System.Security.Cryptography.HashAlgorithmName]::SHA256, [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $usages = [System.Security.Cryptography.OidCollection]::new()
    $usages.Add([System.Security.Cryptography.Oid]::new('1.3.6.1.5.5.7.3.3')) | Out-Null
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($usages, $false))
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($false, $false, 0, $true))
    $now = [System.DateTimeOffset]::UtcNow
    $pfx = Join-Path $env:TEST_TMPDIR 'untrusted.pfx'
    [System.IO.File]::WriteAllBytes($pfx, $request.CreateSelfSigned($now.AddDays(-1), $now.AddDays(1)).Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Pfx, ''))
    $signed = Join-Path $env:TEST_TMPDIR 'untrusted.msix'
    $signScript = $runfiles.Rlocation($env:DX_MSIX_SIGN)
    if (-not $signScript.EndsWith('.ps1')) { throw "DX_MSIX_SIGN is not a .ps1: $signScript" }
    $sign = Invoke-Process -File (Get-Process -Id $PID).Path -Arguments @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $signScript, '-Pfx', $pfx, '-Out', $signed)
    Assert-Equal -Expected 0 -Actual $sign.Exit -What "untrusted sign exit ($($sign.Stderr))"
    $clear = Get-ClearCommand -Name $identity.name
    try {
        $install = Invoke-WindowsPowerShell -Command "$clear; Add-AppxPackage -Path '$signed'"
        Assert-That -Condition ($install.Exit -ne 0) -What 'a package signed by an untrusted certificate installed'
        Assert-That -Condition ("$($install.Output)$($install.Stderr)".Contains('0x800B0109')) -What "untrusted install error: $($install.Stderr)"
    }
    finally {
        $left = Invoke-Appx -Command "@(Get-AppxPackage -Name '$($identity.name)').Count; $clear"
    }
    Assert-Equal -Expected '0' -Actual $left.Trim() -What 'untrusted package is installed'
}

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { [Console]::Error.WriteLine("FAIL: $_") }
    [Environment]::Exit(1)
}
Write-Output 'install_test: all checks passed'
