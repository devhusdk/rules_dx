Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$numbers = 1..1000

Invoke-DxBench ([ordered]@{
        sum_loop = {
            $total = 0
            foreach ($number in $numbers) {
                $total += $number
            }
            $total
        }
        sum_join = { ($numbers -join '+').Length }
    }) -Iterations 20 -Rounds 3
