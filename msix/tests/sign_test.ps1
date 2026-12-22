Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression

Import-Module (Join-Path $PSScriptRoot 'SignTesting.psm1')

function Get-Sha {
    param([byte[]]$Bytes)
    return [System.Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
}

function Test-KeyGone {
    param([string]$KeyLine, [string]$Label)
    $parts = $KeyLine.Substring(4).Split('|')
    if ($parts.Count -lt 3) {
        Add-Failure -What "$Label has no key line: $KeyLine"
        return
    }
    $exists = $false
    if ($parts[2] -eq '0') {
        $exists = [System.Security.Cryptography.CngKey]::Exists($parts[1], [System.Security.Cryptography.CngProvider]::new($parts[0]))
    }
    else {
        $csp = [System.Security.Cryptography.CspParameters]::new([int]$parts[2], $parts[0], $parts[1])
        $csp.Flags = [System.Security.Cryptography.CspProviderFlags]::UseExistingKey
        try {
            [System.Security.Cryptography.RSACryptoServiceProvider]::new($csp).Dispose()
            $exists = $true
        }
        catch {
            $exists = $false
        }
    }
    Assert-That -Condition (-not $exists) -What "$Label left the private key $($parts[1])"
}

function Read-ArgvLog {
    param([string]$Path)
    $calls = [System.Collections.Generic.List[object]]::new()
    $current = [System.Collections.Generic.List[string]]::new()
    if (Test-Path -LiteralPath $Path) {
        foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
            if ($line -ceq '--') {
                $calls.Add($current.ToArray())
                $current = [System.Collections.Generic.List[string]]::new()
            }
            else {
                $current.Add($line)
            }
        }
    }
    return , $calls
}

function Test-ArgvSign {
    param([string]$Label, [string]$LogName, [hashtable]$Extra, [int]$ExpectedExit, [int]$ExpectedCalls, [hashtable]$SignArguments)
    $log = Join-Path $work $LogName
    # Why: the log does not exist before the first call
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $environment = @{ DX_MSIX_SIGNTOOL = $env:DX_MSIX_ARGV_SIGNTOOL; DX_MSIX_ARGV_FILE = $log } + $Extra
    $result = Invoke-Sign -Arguments $SignArguments -Package $env:DX_MSIX_PACKAGE -Environment $environment
    Assert-Equal -Expected $ExpectedExit -Actual $result.Exit -What "$Label exit ($($result.Stderr))"
    $calls = Read-ArgvLog -Path $log
    Assert-Equal -Expected $ExpectedCalls -Actual $calls.Count -What "$Label signtool invocations"
    foreach ($call in $calls) {
        $text = $call -join "`n"
        Assert-That -Condition (-not $text.Contains($env:DX_MSIX_PFX_PASSWORD)) -What "$Label signtool argv has the password"
        Assert-That -Condition ($call -cnotcontains '/p') -What "$Label signtool argv has /p"
        Assert-That -Condition ($call -cnotcontains '/f') -What "$Label signtool argv has /f"
        $at = [Array]::IndexOf($call, '/sha1')
        Assert-That -Condition ($at -ge 0 -and $call.Count -gt $at + 3 -and $call[$at + 1] -ceq $certificate.Thumbprint -and $call[$at + 2] -ceq '/s' -and $call[$at + 3] -ceq 'My') -What "$Label signtool argv is not /sha1 <thumbprint> /s My: $text"
        $key = @($call | Where-Object { $_.StartsWith('key=') })
        Assert-That -Condition ($key.Count -eq 1 -and $key[0] -cne 'key=none') -What "$Label signtool saw no key in the store: $($key -join ',')"
        if ($key.Count -eq 1 -and $key[0] -cne 'key=none') {
            $script:lastKey = $key[0]
        }
    }
    return [pscustomobject]@{ Result = $result; Calls = $calls }
}

function Read-Zip {
    param([byte[]]$Bytes)
    $zip = [System.IO.Compression.ZipArchive]::new([System.IO.MemoryStream]::new($Bytes))
    $entries = [ordered]@{}
    try {
        foreach ($entry in $zip.Entries) {
            $stream = $entry.Open()
            $buffer = [System.IO.MemoryStream]::new()
            try {
                $stream.CopyTo($buffer)
            }
            finally {
                $stream.Dispose()
            }
            $entries[$entry.FullName] = $buffer.ToArray()
        }
    }
    finally {
        $zip.Dispose()
    }
    return $entries
}

function Get-LocalHeaderOffset {
    param([byte[]]$Bytes, [string]$Name)
    $wanted = [System.Text.Encoding]::UTF8.GetBytes($Name)
    for ($offset = 0; $offset + 30 + $wanted.Length -le $Bytes.Length; $offset++) {
        if ($Bytes[$offset] -ne 0x50 -or [System.BitConverter]::ToUInt32($Bytes, $offset) -ne 0x04034b50) {
            continue
        }
        if ([System.BitConverter]::ToUInt16($Bytes, $offset + 26) -eq $wanted.Length -and
            [System.Text.Encoding]::UTF8.GetString($Bytes, $offset + 30, $wanted.Length) -ceq $Name) {
            return $offset
        }
    }
    return -1
}

function Get-AppxDigest {
    param([byte[]]$Content)
    $text = [System.Text.Encoding]::Latin1.GetString($Content)
    $start = $text.IndexOf('APPX')
    $digests = @{}
    if ($start -lt 0) {
        return $digests
    }
    for ($i = $start + 4; $i + 36 -le $Content.Length; $i += 36) {
        $digests[$text.Substring($i, 4)] = [System.Convert]::ToHexString($Content, $i + 4, 32).ToLowerInvariant()
    }
    return $digests
}

function Test-SignedPackage {
    param([string]$Label, [string]$Path, $Identity, $Certificate, [bool]$Timestamped)
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $entries = Read-Zip -Bytes $bytes
    $names = @($entries.Keys)
    Assert-Equal -Expected 'AppxSignature.p7x' -Actual $names[-1] -What "$Label last entry"
    foreach ($name in @($Identity.files.Keys) + @('AppxBlockMap.xml', '[Content_Types].xml', 'AppxMetadata/CodeIntegrity.cat')) {
        Assert-That -Condition ($names -contains $name) -What "$Label has no $name"
    }
    foreach ($name in $Identity.files.Keys) {
        if ($entries.Contains($name)) {
            Assert-Equal -Expected $Identity.files[$name] -Actual (Get-Sha -Bytes $entries[$name]) -What "$Label $name sha256"
        }
    }
    if (-not $entries.Contains('AppxSignature.p7x')) {
        return
    }
    $p7x = $entries['AppxSignature.p7x']
    Assert-Equal -Expected 'PKCX' -Actual ([System.Text.Encoding]::ASCII.GetString($p7x, 0, 4)) -What "$Label signature magic"
    $cms = [System.Security.Cryptography.Pkcs.SignedCms]::new()
    $cms.Decode($p7x[4..($p7x.Length - 1)])
    try {
        $cms.CheckSignature($true)
    }
    catch {
        Add-Failure -What "$Label CMS signature does not verify: $($_.Exception.Message)"
    }
    Assert-Equal -Expected '1.3.6.1.4.1.311.2.1.4' -Actual $cms.ContentInfo.ContentType.Value -What "$Label signed content type"
    Assert-Equal -Expected 1 -Actual $cms.SignerInfos.Count -What "$Label signer count"
    $signer = $cms.SignerInfos[0]
    Assert-Equal -Expected $Certificate.Thumbprint -Actual $signer.Certificate.Thumbprint -What "$Label CMS signer"
    Assert-Equal -Expected '2.16.840.1.101.3.4.2.1' -Actual $signer.DigestAlgorithm.Value -What "$Label digest algorithm"
    $countersigned = @($signer.UnsignedAttributes | Where-Object { $_.Oid.Value -in @('1.3.6.1.4.1.311.3.3.1', '1.2.840.113549.1.9.6') }).Count -gt 0
    Assert-Equal -Expected $Timestamped -Actual $countersigned -What "$Label timestamp countersignature"

    $digests = Get-AppxDigest -Content $cms.ContentInfo.Content
    $signatureOffset = Get-LocalHeaderOffset -Bytes $bytes -Name 'AppxSignature.p7x'
    Assert-That -Condition ($signatureOffset -gt 0) -What "$Label has no AppxSignature.p7x local header"
    if ($signatureOffset -gt 0) {
        Assert-Equal -Expected (Get-Sha -Bytes $bytes[0..($signatureOffset - 1)]) -Actual $digests['AXPC'] -What "$Label AXPC covers every packaged file record"
    }
    Assert-Equal -Expected (Get-Sha -Bytes $entries['AppxBlockMap.xml']) -Actual $digests['AXBM'] -What "$Label AXBM is the block map"
    Assert-Equal -Expected (Get-Sha -Bytes $entries['[Content_Types].xml']) -Actual $digests['AXCT'] -What "$Label AXCT is the content types"
    Assert-Equal -Expected (Get-Sha -Bytes $entries['AppxMetadata/CodeIntegrity.cat']) -Actual $digests['AXCI'] -What "$Label AXCI is the code integrity catalog"
    Assert-That -Condition ($digests.ContainsKey('AXCD')) -What "$Label has no AXCD digest"

    $windows = Get-AuthenticodeSignature -LiteralPath $Path
    Assert-That -Condition ($null -ne $windows.SignerCertificate) -What "$Label Windows sees no signer"
    if ($null -ne $windows.SignerCertificate) {
        Assert-Equal -Expected $Certificate.Thumbprint -Actual $windows.SignerCertificate.Thumbprint -What "$Label Windows signer thumbprint"
        Assert-Equal -Expected $Identity.publisher -Actual $windows.SignerCertificate.Subject -What "$Label Windows signer subject"
    }
    Assert-Equal -Expected 'UnknownError' -Actual $windows.Status -What "$Label Windows status of an untrusted test certificate"
    Assert-That -Condition ($windows.StatusMessage.Contains('root certificate which is not trusted')) -What "$Label Windows status message: $($windows.StatusMessage)"

    $firstData = 30 + [System.BitConverter]::ToUInt16($bytes, 26) + [System.BitConverter]::ToUInt16($bytes, 28)
    $tampered = [byte[]]$bytes.Clone()
    $tampered[$firstData] = $tampered[$firstData] -bxor 1
    $tamperedPath = "$Path.tampered.msix"
    [System.IO.File]::WriteAllBytes($tamperedPath, $tampered)
    Assert-Equal -Expected 'HashMismatch' -Actual (Get-AuthenticodeSignature -LiteralPath $tamperedPath).Status -What "$Label Windows status of a changed package"
    Assert-That -Condition ((Get-Sha -Bytes $tampered[0..($signatureOffset - 1)]) -ne $digests['AXPC']) -What "$Label AXPC ignores a changed byte"
}

$package = Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix'
$identity = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
$unsigned = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
$work = $env:TEST_TMPDIR
$env:DX_MSIX_PFX_PASSWORD = 'dx-test-only'

$good = Join-Path $work 'good.pfx'
$certificate = Build-TestCertificate -Subject $identity.publisher -Path $good
$signed = Join-Path $work 'signed.msix'
$result = Invoke-SignProcess -Arguments @('-Pfx', $good, '-Out', $signed)
Assert-Equal -Expected 0 -Actual $result.Exit -What "sign exit ($($result.Stderr))"
if ($result.Exit -eq 0) {
    $digest = (Get-FileHash -LiteralPath $signed -Algorithm SHA256).Hash.ToLowerInvariant()
    $expected = "signed=$signed`nsha256=$digest`npublisher=$($identity.publisher)`nsigner=$($certificate.Thumbprint)`ntimestamp=none"
    Assert-Equal -Expected $expected -Actual ($result.Output.Trim() -replace "`r", '') -What 'sign output'
    Assert-That -Condition ($digest -ne $unsigned) -What 'signed package equals the unsigned package'
    Test-SignedPackage -Label 'signed' -Path $signed -Identity $identity -Certificate $certificate -Timestamped $false
}

Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'sign'

$script:lastKey = ''
$case = Test-ArgvSign -Label 'argv' -LogName 'argv1.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @{ Pfx = $good; Out = (Join-Path $work 'argv1.msix') }
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'argv'
Test-KeyGone -KeyLine $script:lastKey -Label 'argv'

$script:lastKey = ''
$case = Test-ArgvSign -Label 'argv timestamp' -LogName 'argv2.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 2 -SignArguments @{ Pfx = $good; Out = (Join-Path $work 'argv2.msix'); Timestamp = 'http://127.0.0.1:1/' }
if ($case.Calls.Count -eq 2) {
    Assert-That -Condition ([Array]::IndexOf($case.Calls[1], '/tr') -ge 0) -What 'argv timestamp: second signtool call has no /tr'
}
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'argv timestamp'
Test-KeyGone -KeyLine $script:lastKey -Label 'argv timestamp'

$script:lastKey = ''
Test-ArgvSign -Label 'failing signtool' -LogName 'argv3.log' -Extra @{ DX_MSIX_ARGV_EXIT = '1' } -ExpectedExit 1 -ExpectedCalls 1 -SignArguments @{ Pfx = $good; Out = (Join-Path $work 'argv3.msix') } | Out-Null
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'failing signtool'
Test-KeyGone -KeyLine $script:lastKey -Label 'failing signtool'

$flags = [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet -bor [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::PersistKeySet
foreach ($marker in @($false, $true)) {
    $label = if ($marker) { 'stale marker' } else { 'existing certificate' }
    $own = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($good, $env:DX_MSIX_PFX_PASSWORD, $flags)
    if ($marker) {
        $own.FriendlyName = 'msix_sign temporary'
    }
    $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
    $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
    $store.Add($own)
    $store.Close()
    $script:lastKey = ''
    try {
        Test-ArgvSign -Label $label -LogName "argv-$($marker).log" -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @{ Pfx = $good; Out = (Join-Path $work "argv-$($marker).msix") } | Out-Null
        $left = Get-StoreCertificate -Thumbprint $certificate.Thumbprint
        if ($marker) {
            Assert-Equal -Expected 0 -Actual $left.Count -What "$label left the certificate in CurrentUser\My"
            Test-KeyGone -KeyLine $script:lastKey -Label $label
        }
        else {
            Assert-Equal -Expected 1 -Actual $left.Count -What "$label removed the user's certificate"
            Assert-That -Condition ($left.Count -eq 1 -and $left[0].HasPrivateKey) -What "$label removed the user's private key"
        }
    }
    finally {
        $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
        foreach ($found in $store.Certificates.Find([System.Security.Cryptography.X509Certificates.X509FindType]::FindByThumbprint, $certificate.Thumbprint, $false)) {
            $store.Remove($found)
        }
        $store.Close()
        try {
            $key = [System.Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($own)
            if ($key -is [System.Security.Cryptography.RSACng]) {
                $key.Key.Delete()
            }
        }
        catch {
            Write-Verbose "the test private key was already gone: $($_.Exception.Message)"
        }
    }
}

$public = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($certificate.RawData)
$public.FriendlyName = 'user public only'
$store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
$store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
$store.Add($public)
$store.Close()
$script:lastKey = ''
try {
    Test-ArgvSign -Label 'keyless certificate' -LogName 'argv-keyless.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @{ Pfx = $good; Out = (Join-Path $work 'argv-keyless.msix') } | Out-Null
    $left = Get-StoreCertificate -Thumbprint $certificate.Thumbprint
    Assert-Equal -Expected 1 -Actual $left.Count -What 'keyless certificate was not restored to CurrentUser\My'
    Assert-That -Condition ($left.Count -eq 1 -and -not $left[0].HasPrivateKey) -What 'keyless certificate got a private key'
    Assert-That -Condition ($left.Count -eq 1 -and $left[0].FriendlyName -ceq 'user public only') -What 'keyless certificate lost its FriendlyName'
    Test-KeyGone -KeyLine $script:lastKey -Label 'keyless certificate'
}
finally {
    $store = [System.Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
    $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
    foreach ($found in $store.Certificates.Find([System.Security.Cryptography.X509Certificates.X509FindType]::FindByThumbprint, $certificate.Thumbprint, $false)) {
        $store.Remove($found)
    }
    $store.Close()
}

$arm64 = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_ARM64 -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
Assert-Equal -Expected 'arm64' -Actual $arm64.arch -What 'arm64 package arch'
$signedArm64 = Join-Path $work 'signed-arm64.msix'
$result = Invoke-Sign -Arguments @{ Pfx = $good; Out = $signedArm64 } -Package $env:DX_MSIX_ARM64
Assert-Equal -Expected 0 -Actual $result.Exit -What "arm64 sign exit ($($result.Stderr))"
if ($result.Exit -eq 0) {
    Test-SignedPackage -Label 'arm64' -Path $signedArm64 -Identity $arm64 -Certificate $certificate -Timestamped $false
}
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'arm64 sign'
Assert-Equal -Expected $unsigned -Actual (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -What 'unsigned package changed on disk'
Assert-Equal -Expected $unsigned -Actual $identity.package_sha256 -What 'unsigned package differs from its identity'

$unspaced = Join-Path $work 'unspaced.pfx'
Build-TestCertificate -Subject ($identity.publisher -replace ', ', ',') -Path $unspaced | Out-Null
$unspacedOut = Join-Path $work 'unspaced.msix'
$result = Invoke-Sign -Arguments @{ Pfx = $unspaced; Out = $unspacedOut }
Assert-Equal -Expected 0 -Actual $result.Exit -What "publisher without spaces exit ($($result.Stderr))"

Complete-SignTest -Name 'sign_test'
