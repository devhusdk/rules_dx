Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module (Join-Path $PSScriptRoot 'SignTesting.psm1')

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

$identity = Get-Content -LiteralPath (Find-Runfile -Paths $env:DX_MSIX_PACKAGE -Suffix '.msix.identity.json') -Raw | ConvertFrom-Json -AsHashtable
$work = $env:TEST_TMPDIR
$env:DX_MSIX_PFX_PASSWORD = 'dx-test-only'

$good = Join-Path $work 'good.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $good | Out-Null
$server = Join-Path $work 'server.pfx'
Build-TestCertificate -Subject $identity.publisher -Path $server -Usage '1.3.6.1.5.5.7.3.1' | Out-Null
$rejected = Join-Path $work 'rejected.msix'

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

Complete-SignTest -Name 'sign_options_test'
