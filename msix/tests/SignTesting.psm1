using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$runfiles = [Runfiles]::Create()
$failures = [System.Collections.Generic.List[string]]::new()
$codeSigning = '1.3.6.1.5.5.7.3.3'
$sign = $runfiles.Rlocation($env:DX_MSIX_SIGN)
if (-not $sign.EndsWith('.ps1')) { throw "DX_MSIX_SIGN is not a .ps1: $sign" }

function Add-Failure {
    param([string]$What)
    $failures.Add($What)
}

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

function Build-TestCertificate {
    param([string]$Subject, [string]$Path, [string]$Usage = $codeSigning, [int]$FromDays = -1, [int]$ToDays = 1)
    $rsa = [System.Security.Cryptography.RSA]::Create(2048)
    $request = [System.Security.Cryptography.X509Certificates.CertificateRequest]::new(
        $Subject, $rsa, [System.Security.Cryptography.HashAlgorithmName]::SHA256, [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $usages = [System.Security.Cryptography.OidCollection]::new()
    $usages.Add([System.Security.Cryptography.Oid]::new($Usage)) | Out-Null
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension]::new($usages, $false))
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509KeyUsageExtension]::new(
            [System.Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature, $true))
    $request.CertificateExtensions.Add([System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]::new($false, $false, 0, $true))
    $now = [System.DateTimeOffset]::UtcNow
    $certificate = $request.CreateSelfSigned($now.AddDays($FromDays), $now.AddDays($ToDays))
    [System.IO.File]::WriteAllBytes($Path, $certificate.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Pfx, $env:DX_MSIX_PFX_PASSWORD))
    return $certificate
}

function Invoke-Sign {
    param([hashtable]$Arguments, [string]$Package = $env:DX_MSIX_PACKAGE, [hashtable]$Environment = @{})
    $variables = @{ DX_MSIX_PACKAGE = $Package } + $Environment
    $saved = @{}
    foreach ($name in $variables.Keys) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name)
        [Environment]::SetEnvironmentVariable($name, $variables[$name])
    }
    $console = [Console]::Error
    $errors = [System.IO.StringWriter]::new()
    [Console]::SetError($errors)
    try {
        $global:LASTEXITCODE = 0
        $output = & $sign @Arguments | Out-String
        $exit = $LASTEXITCODE
    }
    finally {
        [Console]::SetError($console)
        foreach ($name in $saved.Keys) {
            [Environment]::SetEnvironmentVariable($name, $saved[$name])
        }
    }
    return [pscustomobject]@{ Exit = $exit; Output = $output; Stderr = $errors.ToString() }
}

function Invoke-SignProcess {
    param([string[]]$Arguments)
    $start = [System.Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $sign) + $Arguments) {
        $start.ArgumentList.Add($argument)
    }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($start)
    $errors = $process.StandardError.ReadToEndAsync()
    $output = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    return [pscustomobject]@{ Exit = $process.ExitCode; Output = $output; Stderr = $errors.Result }
}

function Assert-Refused {
    param([string]$Label, $Result, [int]$Exit, [string]$Message, [string]$Out)
    Assert-Equal -Expected $Exit -Actual $Result.Exit -What "$Label exit ($($Result.Stderr))"
    Assert-That -Condition ($Result.Stderr.Contains($Message)) -What "$Label stderr: $($Result.Stderr)"
    Assert-Equal -Expected '' -Actual $Result.Output.Trim() -What "$Label stdout"
    Assert-That -Condition (-not (Test-Path -LiteralPath $Out)) -What "$Label left $Out"
}

function Get-StoreCertificate {
    param([string]$Thumbprint)
    $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
    $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadOnly)
    try {
        return , @($store.Certificates | Where-Object { $_.Thumbprint -ceq $Thumbprint })
    }
    finally {
        $store.Close()
    }
}

function Test-NoStoreCert {
    param([string]$Thumbprint, [string]$Label)
    Assert-Equal -Expected 0 -Actual (Get-StoreCertificate -Thumbprint $Thumbprint).Count -What "$Label left the certificate in CurrentUser\My"
}

function Complete-SignTest {
    param([string]$Name)
    if ($failures.Count -gt 0) {
        $failures | ForEach-Object { [Console]::Error.WriteLine("FAIL: $_") }
        [Environment]::Exit(1)
    }
    Write-Output "${Name}: all checks passed"
}

Export-ModuleMember -Function @(
    'Add-Failure'
    'Find-Runfile'
    'Assert-That'
    'Assert-Equal'
    'Build-TestCertificate'
    'Invoke-Sign'
    'Invoke-SignProcess'
    'Assert-Refused'
    'Get-StoreCertificate'
    'Test-NoStoreCert'
    'Complete-SignTest'
)
