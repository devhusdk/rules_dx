using module Runfiles

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression

$runfiles = [Runfiles]::Create()
$failures = [System.Collections.Generic.List[string]]::new()
$codeSigning = '1.3.6.1.5.5.7.3.3'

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

function Get-Sha {
    param([byte[]]$Bytes)
    return [System.Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($Bytes)).ToLowerInvariant()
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
    param([string[]]$Arguments, [string]$Package = $env:DX_MSIX_PACKAGE, [hashtable]$Environment = @{})
    $start = [System.Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
    foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $sign)) {
        $start.ArgumentList.Add($argument)
    }
    $start.Environment['DX_MSIX_PACKAGE'] = $Package
    foreach ($name in $Environment.Keys) {
        $start.Environment[$name] = $Environment[$name]
    }
    foreach ($argument in $Arguments) {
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

function Test-KeyGone {
    param([string]$KeyLine, [string]$Label)
    $parts = $KeyLine.Substring(4).Split('|')
    if ($parts.Count -lt 3) {
        $failures.Add("$Label has no key line: $KeyLine")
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
    param([string]$Label, [string]$LogName, [hashtable]$Extra, [int]$ExpectedExit, [int]$ExpectedCalls, [string[]]$SignArguments)
    $log = Join-Path $work $LogName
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
        $failures.Add("$Label CMS signature does not verify: $($_.Exception.Message)")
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

function Open-TimestampServer {
    param([int]$Status)
    $http = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $http.Start()
    $port = $http.LocalEndpoint.Port
    $code = $Status
    $job = Start-ThreadJob -ScriptBlock {
        $listener = $using:http
        $statusCode = $using:code
        $served = 0
        while ($true) {
            try {
                $client = $listener.AcceptTcpClient()
            }
            catch {
                break
            }
            $served++
            try {
                $stream = $client.GetStream()
                $stream.ReadTimeout = 5000
                $request = ''
                $buffer = New-Object byte[] 4096
                while (-not $request.Contains("`r`n`r`n")) {
                    $read = $stream.Read($buffer, 0, $buffer.Length)
                    if ($read -le 0) { break }
                    $request += [System.Text.Encoding]::ASCII.GetString($buffer, 0, $read)
                }
                $reply = [System.Text.Encoding]::ASCII.GetBytes("HTTP/1.1 $statusCode Dx`r`nContent-Length: 0`r`nConnection: close`r`n`r`n")
                $stream.Write($reply, 0, $reply.Length)
                $stream.Flush()
            }
            catch {
                Write-Verbose "connection failed: $($_.Exception.Message)"
            }
            finally {
                $client.Close()
            }
        }
        $served
    }
    return [pscustomobject]@{ Http = $http; Job = $job; Url = "http://127.0.0.1:$port/" }
}

function Close-TimestampServer {
    param($Server)
    $Server.Http.Stop()
    $null = Wait-Job -Job $Server.Job
    $served = Receive-Job -Job $Server.Job
    Remove-Job -Job $Server.Job
    return [int]($served | Select-Object -Last 1)
}

function Assert-Refused {
    param([string]$Label, $Result, [int]$Exit, [string]$Message, [string]$Out)
    Assert-Equal -Expected $Exit -Actual $Result.Exit -What "$Label exit ($($Result.Stderr))"
    Assert-That -Condition ($Result.Stderr.Contains($Message)) -What "$Label stderr: $($Result.Stderr)"
    Assert-Equal -Expected '' -Actual $Result.Output.Trim() -What "$Label stdout"
    Assert-That -Condition (-not (Test-Path -LiteralPath $Out)) -What "$Label left $Out"
}

$sign = $runfiles.Rlocation($env:DX_MSIX_SIGN)
if (-not $sign.EndsWith('.ps1')) { throw "DX_MSIX_SIGN is not a .ps1: $sign" }
$package = Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix'
$identity = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
$unsigned = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
$work = $env:TEST_TMPDIR
$env:DX_MSIX_PFX_PASSWORD = 'dx-test-only'

$good = Join-Path $work 'good.pfx'
$certificate = Build-TestCertificate -Subject $identity.publisher -Path $good
$signed = Join-Path $work 'signed.msix'
$result = Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $signed)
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
$case = Test-ArgvSign -Label 'argv' -LogName 'argv1.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @('-Pfx', $good, '-Out', (Join-Path $work 'argv1.msix'))
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'argv'
Test-KeyGone -KeyLine $script:lastKey -Label 'argv'

$script:lastKey = ''
$case = Test-ArgvSign -Label 'argv timestamp' -LogName 'argv2.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 2 -SignArguments @('-Pfx', $good, '-Out', (Join-Path $work 'argv2.msix'), '-Timestamp', 'http://127.0.0.1:1/')
if ($case.Calls.Count -eq 2) {
    Assert-That -Condition ([Array]::IndexOf($case.Calls[1], '/tr') -ge 0) -What 'argv timestamp: second signtool call has no /tr'
}
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'argv timestamp'
Test-KeyGone -KeyLine $script:lastKey -Label 'argv timestamp'

$script:lastKey = ''
Test-ArgvSign -Label 'failing signtool' -LogName 'argv3.log' -Extra @{ DX_MSIX_ARGV_EXIT = '1' } -ExpectedExit 1 -ExpectedCalls 1 -SignArguments @('-Pfx', $good, '-Out', (Join-Path $work 'argv3.msix')) | Out-Null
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
        Test-ArgvSign -Label $label -LogName "argv-$($marker).log" -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @('-Pfx', $good, '-Out', (Join-Path $work "argv-$($marker).msix")) | Out-Null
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
    Test-ArgvSign -Label 'keyless certificate' -LogName 'argv-keyless.log' -Extra @{} -ExpectedExit 0 -ExpectedCalls 1 -SignArguments @('-Pfx', $good, '-Out', (Join-Path $work 'argv-keyless.msix')) | Out-Null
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
$result = Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $signedArm64) -Package $env:DX_MSIX_ARM64
Assert-Equal -Expected 0 -Actual $result.Exit -What "arm64 sign exit ($($result.Stderr))"
if ($result.Exit -eq 0) {
    Test-SignedPackage -Label 'arm64' -Path $signedArm64 -Identity $arm64 -Certificate $certificate -Timestamped $false
}
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'arm64 sign'
Assert-Equal -Expected $unsigned -Actual (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -What 'unsigned package changed on disk'
Assert-Equal -Expected $unsigned -Actual $identity.package_sha256 -What 'unsigned package differs from its identity'

$rejected = Join-Path $work 'rejected.msix'
$wrong = Join-Path $work 'wrong.pfx'
Build-TestCertificate -Subject 'CN=SomeoneElse' -Path $wrong | Out-Null
Assert-Refused -Label 'publisher mismatch' -Result (Invoke-Sign -Arguments @('-Pfx', $wrong, '-Out', $rejected)) -Exit 3 -Message "certificate subject CN=SomeoneElse does not match the package publisher $($identity.publisher)" -Out $rejected

$unspaced = Join-Path $work 'unspaced.pfx'
Build-TestCertificate -Subject ($identity.publisher -replace ', ', ',') -Path $unspaced | Out-Null
$unspacedOut = Join-Path $work 'unspaced.msix'
$result = Invoke-Sign -Arguments @('-Pfx', $unspaced, '-Out', $unspacedOut)
Assert-Equal -Expected 0 -Actual $result.Exit -What "publisher without spaces exit ($($result.Stderr))"

$expired = Join-Path $work 'expired.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $expired -Usage $codeSigning -FromDays -3 -ToDays -2 | Out-Null
Assert-Refused -Label 'expired certificate' -Result (Invoke-Sign -Arguments @('-Pfx', $expired, '-Out', $rejected)) -Exit 3 -Message "certificate $expired is valid only from" -Out $rejected
$future = Join-Path $work 'future.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $future -Usage $codeSigning -FromDays 2 -ToDays 3 | Out-Null
Assert-Refused -Label 'not yet valid certificate' -Result (Invoke-Sign -Arguments @('-Pfx', $future, '-Out', $rejected)) -Exit 3 -Message "certificate $future is valid only from" -Out $rejected

$env:DX_MSIX_PFX_PASSWORD = 'not-the-password'
Assert-Refused -Label 'wrong password' -Result (Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $rejected)) -Exit 3 -Message "msix_sign: cannot open certificate $good" -Out $rejected
Test-NoStoreCert -Thumbprint $certificate.Thumbprint -Label 'wrong password'
$env:DX_MSIX_PFX_PASSWORD = 'dx-test-only'

$public = Join-Path $work 'public.cer'
[System.IO.File]::WriteAllBytes($public, $certificate.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Cert))
Assert-Refused -Label 'public certificate' -Result (Invoke-Sign -Arguments @('-Pfx', $public, '-Out', $rejected)) -Exit 3 -Message "certificate $public has no private key" -Out $rejected

$server = Join-Path $work 'server.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $server -Usage '1.3.6.1.5.5.7.3.1' | Out-Null
Assert-Refused -Label 'server certificate' -Result (Invoke-Sign -Arguments @('-Pfx', $server, '-Out', $rejected)) -Exit 1 -Message 'msix_sign: signtool failed with exit code 1' -Out $rejected

$kept = Join-Path $work 'kept.msix'
[System.IO.File]::WriteAllText($kept, 'existing')
$result = Invoke-Sign -Arguments @('-Pfx', $server, '-Out', $kept)
Assert-Equal -Expected 1 -Actual $result.Exit -What "failed sign over an existing file exit ($($result.Stderr))"
Assert-Equal -Expected 'existing' -Actual ([System.IO.File]::ReadAllText($kept)) -What 'failed sign changed the existing output'
Assert-Equal -Expected 0 -Actual @(Get-ChildItem -LiteralPath $work -Filter 'kept.*.signing.msix').Count -What 'failed sign left a staging file'

foreach ($case in @(@{ Label = 'rejected timestamp'; Status = 500 }, @{ Label = 'invalid timestamp response'; Status = 200 })) {
    $timestamp = Open-TimestampServer -Status $case.Status
    $result = Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $rejected, '-Timestamp', $timestamp.Url)
    $served = Close-TimestampServer -Server $timestamp
    Assert-Refused -Label $case.Label -Result $result -Exit 4 -Message "msix_sign: timestamp server $($timestamp.Url) rejected the request, sent an invalid response, or could not be reached" -Out $rejected
    Assert-That -Condition ($served -ge 1) -What "$($case.Label): the server got no request"
}

$closedUrl = 'http://127.0.0.1:1/'
Assert-Refused -Label 'unreachable timestamp' -Result (Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $rejected, '-Timestamp', $closedUrl)) -Exit 4 -Message "timestamp server $closedUrl rejected" -Out $rejected
$timestamp = Open-TimestampServer -Status 200
$result = Invoke-Sign -Arguments @('-Pfx', $server, '-Out', $rejected, '-Timestamp', $timestamp.Url)
$served = Close-TimestampServer -Server $timestamp
Assert-Refused -Label 'server certificate with timestamp' -Result $result -Exit 1 -Message 'msix_sign: signtool failed with exit code 1' -Out $rejected
Assert-Equal -Expected 0 -Actual $served -What 'server certificate with timestamp: the server got a request'
Assert-Refused -Label 'timestamp scheme' -Result (Invoke-Sign -Arguments @('-Pfx', $good, '-Out', $rejected, '-Timestamp', 'ftp://127.0.0.1/')) -Exit 2 -Message '-Timestamp ftp://127.0.0.1/ is not an http or https URL' -Out $rejected

Assert-Refused -Label 'missing certificate' -Result (Invoke-Sign -Arguments @('-Out', $rejected)) -Exit 2 -Message 'msix_sign: pass -Pfx' -Out $rejected
Assert-Refused -Label 'missing output' -Result (Invoke-Sign -Arguments @('-Pfx', $good)) -Exit 2 -Message 'msix_sign: pass -Out' -Out $rejected
Assert-Refused -Label 'absent certificate' -Result (Invoke-Sign -Arguments @('-Pfx', (Join-Path $work 'absent.pfx'), '-Out', $rejected)) -Exit 2 -Message 'does not exist' -Out $rejected

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { [Console]::Error.WriteLine("FAIL: $_") }
    [Environment]::Exit(1)
}
Write-Output 'sign_test: all checks passed'
