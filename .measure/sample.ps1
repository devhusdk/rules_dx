param([string]$Out)
$ErrorActionPreference = 'Continue'
while ($true) {
    $memory = Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
    $cpu = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'"
    $disks = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk | ForEach-Object {
        [ordered]@{ name = $_.Name; queue = $_.CurrentDiskQueueLength; idle = $_.PercentIdleTime; read = $_.DiskReadBytesPersec; write = $_.DiskWriteBytesPersec; reads = $_.DiskReadsPersec; writes = $_.DiskWritesPersec }
    }
    $groups = Get-Process | Group-Object -Property ProcessName | ForEach-Object {
        [ordered]@{
            name = $_.Name; count = $_.Count
            ws_mb = [int](($_.Group | Measure-Object WorkingSet64 -Sum).Sum / 1MB)
            private_mb = [int](($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
            cpu_s = [math]::Round(($_.Group | Measure-Object CPU -Sum).Sum, 1)
        }
    } | Sort-Object { -$_.private_mb } | Select-Object -First 14
    $defender = Get-Process -Name MsMpEng -ErrorAction SilentlyContinue
    [ordered]@{
        at_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        available_mb = $memory.AvailableMBytes
        committed_mb = [int]($memory.CommittedBytes / 1MB)
        commit_limit_mb = [int]($memory.CommitLimit / 1MB)
        pages_in = $memory.PagesInputPersec
        pages_out = $memory.PagesOutputPersec
        cpu_pct = $cpu.PercentProcessorTime
        defender_cpu_s = if ($defender) { [math]::Round($defender.CPU, 1) } else { $null }
        disks = @($disks)
        processes = @($groups)
    } | ConvertTo-Json -Compress -Depth 4 | Add-Content -LiteralPath $Out
    Start-Sleep -Seconds 10
}
