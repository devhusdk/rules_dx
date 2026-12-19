Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'SignTesting.psm1')

$identity = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
$work = $env:TEST_TMPDIR
$env:DX_MSIX_PFX_PASSWORD = 'dx-test-only'

$good = Join-Path $work 'good.pfx'
$certificate = Build-TestCertificate -Subject $identity.publisher -Path $good
$rejected = Join-Path $work 'rejected.msix'
$wrong = Join-Path $work 'wrong.pfx'
Build-TestCertificate -Subject 'CN=SomeoneElse' -Path $wrong | Out-Null
Assert-Refused -Label 'publisher mismatch' -Result (Invoke-Sign -Arguments @('-Pfx', $wrong, '-Out', $rejected)) -Exit 3 -Message "certificate subject CN=SomeoneElse does not match the package publisher $($identity.publisher)" -Out $rejected

$expired = Join-Path $work 'expired.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $expired -FromDays -3 -ToDays -2 | Out-Null
Assert-Refused -Label 'expired certificate' -Result (Invoke-Sign -Arguments @('-Pfx', $expired, '-Out', $rejected)) -Exit 3 -Message "certificate $expired is valid only from" -Out $rejected
$future = Join-Path $work 'future.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $future -FromDays 2 -ToDays 3 | Out-Null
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

Complete-SignTest -Name 'sign_refusal_test'
