using module Runfiles

param(
    [string]$Pfx,
    [string]$Out,
    [string]$Timestamp
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Exit-Sign {
    param([int]$Code, [string]$Message)
    [Console]::Error.WriteLine("msix_sign: $Message")
    exit $Code
}

function Resolve-Runfile {
    param($Runfiles, [string]$Paths, [string]$Suffix)
    foreach ($path in ($Paths -split ' ')) {
        if ($path.EndsWith($Suffix, [System.StringComparison]::OrdinalIgnoreCase)) {
            return $Runfiles.Rlocation($path)
        }
    }
    throw "no $Suffix among $Paths"
}

function Resolve-UserPath {
    param([string]$Path)
    if (-not [System.IO.Path]::IsPathRooted($Path) -and $env:BUILD_WORKING_DIRECTORY) {
        $Path = Join-Path $env:BUILD_WORKING_DIRECTORY $Path
    }
    return [System.IO.Path]::GetFullPath($Path)
}

function Get-FileSha256 {
    param([string]$Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Invoke-Signtool {
    param([string]$Signtool, [string[]]$Arguments)
    $output = & $Signtool @Arguments 2>&1 | Out-String
    return [pscustomobject]@{ Exit = $LASTEXITCODE; Output = $output.Trim() }
}

$tempName = 'msix_sign temporary'

function Enter-SignLock {
    param([string]$Thumbprint)
    $mutex = [System.Threading.Mutex]::new($false, "Global\msix_sign_$Thumbprint")
    try {
        if (-not $mutex.WaitOne([TimeSpan]::FromMinutes(10))) {
            $mutex.Dispose()
            throw "timed out waiting for another signing run with certificate $Thumbprint"
        }
    }
    catch [System.Threading.AbandonedMutexException] {
        Write-Verbose "another signing run for $Thumbprint ended without releasing the lock"
    }
    return $mutex
}

function Import-SigningCertificate {
    param([string]$Path, [string]$Thumbprint)
    $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
    $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
    try {
        $existing = $store.Certificates.Find([System.Security.Cryptography.X509Certificates.X509FindType]::FindByThumbprint, $Thumbprint, $false)
        $stale = $existing.Count -gt 0 -and $existing[0].FriendlyName -ceq $tempName
        if ($existing.Count -gt 0 -and $existing[0].HasPrivateKey) {
            return [pscustomobject]@{ Certificate = $existing[0]; Owned = $stale; Restore = $null }
        }
        $restore = $null
        if ($existing.Count -gt 0 -and -not $stale) {
            $restore = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($existing[0].RawData)
            $restore.FriendlyName = $existing[0].FriendlyName
        }
        $flags = [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet -bor [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::PersistKeySet
        $loaded = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($Path, $env:DX_MSIX_PFX_PASSWORD, $flags)
        $import = [pscustomobject]@{ Certificate = $loaded; Owned = $true; Restore = $restore }
        try {
            $loaded.FriendlyName = $tempName
            foreach ($found in $existing) {
                $store.Remove($found)
            }
            $store.Add($loaded)
        }
        catch {
            Clear-PrivateKey -Certificate $loaded
            if ($restore) {
                $store.Add($restore)
            }
            throw
        }
        return $import
    }
    finally {
        $store.Close()
    }
}

function Clear-PrivateKey {
    param($Certificate)
    try {
        $key = [System.Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($Certificate)
        if ($null -eq $key) {
            $key = [System.Security.Cryptography.X509Certificates.ECDsaCertificateExtensions]::GetECDsaPrivateKey($Certificate)
        }
        if ($key -is [System.Security.Cryptography.RSACng]) {
            $key.Key.Delete()
        }
        elseif ($key -is [System.Security.Cryptography.ECDsaCng]) {
            $key.Key.Delete()
        }
        elseif ($key -is [System.Security.Cryptography.RSACryptoServiceProvider]) {
            $key.PersistKeyInCsp = $false
            $key.Clear()
        }
    }
    catch {
        [Console]::Error.WriteLine("msix_sign: cannot delete the private key of $($Certificate.Thumbprint): $($_.Exception.Message)")
    }
}

function Clear-SigningCertificate {
    param($Import)
    if (-not $Import -or -not $Import.Owned) {
        return
    }
    $certificate = $Import.Certificate
    try {
        $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
        try {
            foreach ($found in $store.Certificates.Find([System.Security.Cryptography.X509Certificates.X509FindType]::FindByThumbprint, $certificate.Thumbprint, $false)) {
                $store.Remove($found)
            }
        }
        finally {
            $store.Close()
        }
    }
    catch {
        [Console]::Error.WriteLine("msix_sign: cannot remove certificate $($certificate.Thumbprint) from the store: $($_.Exception.Message)")
    }
    Clear-PrivateKey -Certificate $certificate
    if ($Import.Restore) {
        try {
            $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
            $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
            try {
                $store.Add($Import.Restore)
            }
            finally {
                $store.Close()
            }
        }
        catch {
            [Console]::Error.WriteLine("msix_sign: cannot restore certificate $($certificate.Thumbprint) to the store: $($_.Exception.Message)")
        }
    }
}

function Copy-Package {
    param([string]$Package, [string]$Target)
    Copy-Item -LiteralPath $Package -Destination $Target -Force
    Set-ItemProperty -LiteralPath $Target -Name IsReadOnly -Value $false
}

if (-not $Pfx) {
    Exit-Sign -Code 2 -Message 'pass -Pfx <certificate.pfx>'
}
if (-not $Out) {
    Exit-Sign -Code 2 -Message 'pass -Out <signed.msix>'
}
if ($Timestamp) {
    $uri = $null
    if (-not [System.Uri]::TryCreate($Timestamp, [System.UriKind]::Absolute, [ref]$uri) -or $uri.Scheme -notin @('http', 'https')) {
        Exit-Sign -Code 2 -Message "-Timestamp $Timestamp is not an http or https URL"
    }
}
$certificatePath = Resolve-UserPath -Path $Pfx
if (-not (Test-Path -LiteralPath $certificatePath -PathType Leaf)) {
    Exit-Sign -Code 2 -Message "certificate $certificatePath does not exist"
}
$target = Resolve-UserPath -Path $Out

try {
    $runfiles = [Runfiles]::Create()
    $package = Resolve-Runfile -Runfiles $runfiles -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix'
    $identity = Get-Content -LiteralPath (Resolve-Runfile -Runfiles $runfiles -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json
    $signtool = Resolve-Runfile -Runfiles $runfiles -Paths $env:DX_MSIX_SIGNTOOL -Suffix 'signtool.exe'
}
catch {
    Exit-Sign -Code 1 -Message $_.Exception.Message
}

try {
    $certificate = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new(
        $certificatePath, $env:DX_MSIX_PFX_PASSWORD, [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet)
}
catch {
    Exit-Sign -Code 3 -Message "cannot open certificate ${certificatePath}: $($_.Exception.Message)"
}
if (-not $certificate.HasPrivateKey) {
    Exit-Sign -Code 3 -Message "certificate $certificatePath has no private key"
}
if ($certificate.NotAfter -lt [DateTime]::Now -or $certificate.NotBefore -gt [DateTime]::Now) {
    Exit-Sign -Code 3 -Message "certificate $certificatePath is valid only from $($certificate.NotBefore.ToString('o')) to $($certificate.NotAfter.ToString('o'))"
}
try {
    $publisher = [System.Security.Cryptography.X509Certificates.X500DistinguishedName]::new($identity.publisher)
}
catch {
    Exit-Sign -Code 3 -Message "package publisher $($identity.publisher) is not a valid distinguished name: $($_.Exception.Message)"
}
if ($certificate.SubjectName.Decode(0) -cne $publisher.Decode(0)) {
    Exit-Sign -Code 3 -Message "certificate subject $($certificate.Subject) does not match the package publisher $($identity.publisher)"
}

$arguments = @('sign', '/fd', 'SHA256', '/sha1', $certificate.Thumbprint, '/s', 'My')
$staging = Join-Path ([System.IO.Path]::GetDirectoryName($target)) ('{0}.{1}.signing{2}' -f [System.IO.Path]::GetFileNameWithoutExtension($target), $PID, [System.IO.Path]::GetExtension($target))
$failCode = 0
$failMessage = ''
$lock = $null
$import = $null
try {
    $lock = Enter-SignLock -Thumbprint $certificate.Thumbprint
    try {
        $import = Import-SigningCertificate -Path $certificatePath -Thumbprint $certificate.Thumbprint
    }
    catch {
        $failCode = 3
        $failMessage = "cannot open certificate ${certificatePath}: $($_.Exception.Message)"
    }
    if ($failCode -ne 0) {
        throw $failMessage
    }
    Copy-Package -Package $package -Target $staging
    $result = Invoke-Signtool -Signtool $signtool -Arguments ($arguments + @($staging))
    if ($result.Exit -ne 0) {
        $failCode = 1
        $failMessage = "signtool failed with exit code $($result.Exit)`n$($result.Output)"
    }
    elseif ($Timestamp) {
        Copy-Package -Package $package -Target $staging
        $result = Invoke-Signtool -Signtool $signtool -Arguments ($arguments + @('/tr', $Timestamp, '/td', 'SHA256', $staging))
        if ($result.Exit -ne 0) {
            $failCode = 4
            $failMessage = "timestamp server $Timestamp rejected the request, sent an invalid response, or could not be reached`n$($result.Output)"
        }
    }
    if ($failCode -eq 0) {
        Move-Item -LiteralPath $staging -Destination $target -Force
    }
}
catch {
    if ($failCode -eq 0) {
        $failCode = 1
        $failMessage = $_.Exception.Message
    }
}
finally {
    if (Test-Path -LiteralPath $staging) {
        # Why: a failed cleanup must not replace the signing error
        Remove-Item -LiteralPath $staging -Force -ErrorAction SilentlyContinue
    }
    Clear-SigningCertificate -Import $import
    if ($lock) {
        $lock.ReleaseMutex()
        $lock.Dispose()
    }
}
if ($failCode -ne 0) {
    Exit-Sign -Code $failCode -Message $failMessage
}
Write-Output "signed=$target"
Write-Output "sha256=$(Get-FileSha256 -Path $target)"
Write-Output "publisher=$($identity.publisher)"
Write-Output "signer=$($certificate.Thumbprint)"
Write-Output "timestamp=$(if ($Timestamp) { $Timestamp } else { 'none' })"
