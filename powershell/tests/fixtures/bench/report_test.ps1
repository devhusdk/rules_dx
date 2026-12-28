Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Import-Module DxBench

$counter = @{ Runs = 0 }
Invoke-DxBench @{ noop = { $counter.Runs++ } } -Iterations 2 -Rounds 2
if ($counter.Runs -ne 1) {
    throw "one run without DX_BENCH, got $($counter.Runs)"
}

$env:DX_BENCH = '1'
Invoke-DxBench @{ noop = { $counter.Runs++ } } -Iterations 2 -Rounds 2
if ($counter.Runs -ne 5) {
    throw "four measured runs with DX_BENCH, got $($counter.Runs - 1)"
}

$path = Join-Path $env:TEST_UNDECLARED_OUTPUTS_DIR 'dx-bench.json'
$document = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
if ($document.schema -ne 'dx-bench/v1') {
    throw "schema: $($document.schema)"
}
$result = @($document.results)
if ($result.Count -ne 1 -or $result[0].name -ne 'noop' -or $result[0].unit -ne 's' -or $result[0].iterations -ne 4) {
    throw "results: $($document.results | ConvertTo-Json -Compress)"
}
