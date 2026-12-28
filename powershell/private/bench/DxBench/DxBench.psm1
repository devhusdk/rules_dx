function Measure-DxCase {
    [OutputType([System.Collections.Specialized.OrderedDictionary])]
    param([string]$Name, [scriptblock]$Case, [int]$Iterations, [int]$Rounds)

    $times = [double[]]::new($Rounds)
    for ($round = 0; $round -lt $Rounds; $round++) {
        $watch = [System.Diagnostics.Stopwatch]::StartNew()
        for ($i = 0; $i -lt $Iterations; $i++) {
            $null = & $Case
        }
        $watch.Stop()
        $times[$round] = $watch.Elapsed.TotalSeconds / $Iterations
    }
    $mean = ($times | Measure-Object -Average).Average
    $squares = 0.0
    foreach ($time in $times) {
        $squares += [math]::Pow($time - $mean, 2)
    }
    $stddev = if ($Rounds -gt 1) { [math]::Sqrt($squares / ($Rounds - 1)) } else { 0.0 }
    return [ordered]@{
        name       = $Name
        unit       = 's'
        mean       = $mean
        stddev     = $stddev
        iterations = $Iterations * $Rounds
    }
}

function Invoke-DxBench {
    <#
    .SYNOPSIS
    Times each script block of Case and writes dx-bench.json.
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)]
        [System.Collections.IDictionary]$Case,
        [ValidateRange(1, [int]::MaxValue)]
        [int]$Iterations = 100,
        [ValidateRange(1, [int]::MaxValue)]
        [int]$Rounds = 5
    )

    if ($env:DX_BENCH -ne '1') {
        $Iterations = 1
        $Rounds = 1
    }
    if (-not $env:TEST_UNDECLARED_OUTPUTS_DIR) {
        throw 'TEST_UNDECLARED_OUTPUTS_DIR is not set'
    }
    $results = @(foreach ($name in $Case.Keys) {
            Measure-DxCase -Name $name -Case $Case[$name] -Iterations $Iterations -Rounds $Rounds
        })
    $document = [ordered]@{ schema = 'dx-bench/v1'; results = $results }
    $path = Join-Path $env:TEST_UNDECLARED_OUTPUTS_DIR 'dx-bench.json'
    $document | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $path -Encoding utf8NoBOM
}

Export-ModuleMember -Function Invoke-DxBench
