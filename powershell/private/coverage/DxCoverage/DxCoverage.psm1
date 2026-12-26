Import-Module Pester -RequiredVersion 5.7.1 -Global

function Invoke-DxPester {
    <#
    .SYNOPSIS
        Runs the Pester test files in -Path and exits with 1 when a test fails or no test exists.
    .DESCRIPTION
        Writes the LCOV coverage of the sources the target declares when COVERAGE_DIR is set.
    #>
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)]
        [string[]]$Path
    )
    foreach ($file in $Path) {
        if (-not (Test-Path -Path $file)) {
            [Console]::Error.WriteLine("$file does not exist.")
            exit 1
        }
    }
    $config = New-PesterConfiguration
    $config.Run.Path = $Path
    $config.Run.PassThru = $true
    $config.Output.Verbosity = 'Detailed'
    $sources = @(Get-DxCoverageSource)
    if ($env:COVERAGE_DIR -and $sources.Count -gt 0) {
        $config.CodeCoverage.Enabled = $true
        $config.CodeCoverage.Path = @($sources | ForEach-Object { $_.Path })
    }
    $session = $PSCmdlet.SessionState
    $result = $session.InvokeCommand.InvokeScript($session, [scriptblock]::Create('Invoke-Pester -Configuration $args[0]'), $config)[0]
    if (-not $result) {
        exit 1
    }
    Write-DxPesterCoverage -Result $result
    if ($result.Result -eq 'Failed') {
        exit 1
    }
    if ($result.TotalCount -eq 0) {
        $target = if ($env:TEST_TARGET) { $env:TEST_TARGET } else { 'This target' }
        [Console]::Error.WriteLine("$target contains no tests. Add one, or remove the target.")
        exit 1
    }
}

function Get-DxCoverageSource {
    if (-not $env:DX_POWERSHELL_COVERAGE_SOURCES) {
        return
    }
    foreach ($line in Get-Content -LiteralPath (Get-DxRunfilesPath $env:DX_POWERSHELL_COVERAGE_SOURCES)) {
        $rlocation, $name = $line -split "`t", 2
        [pscustomobject]@{ Path = Get-DxRunfilesPath $rlocation; Name = $name }
    }
}

function Get-DxRunfilesPath {
    param(
        [Parameter(Mandatory)]
        [string]$Rlocation
    )
    $manifest = @($env:RUNFILES_MANIFEST_FILE, "$env:RUNFILES_DIR/MANIFEST", "$($env:RUNFILES_DIR)_manifest") |
        Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } |
        Select-Object -First 1
    if ($manifest) {
        foreach ($entry in [System.IO.File]::ReadLines($manifest)) {
            $escaped = $entry.StartsWith(' ')
            if ($escaped) {
                $entry = $entry.Substring(1)
            }
            $key, $target = $entry.Split(' ', 2)
            if (-not $target) {
                continue
            }
            if ($escaped) {
                $key = $key.Replace('\s', ' ').Replace('\n', "`n").Replace('\b', '\')
                $target = $target.Replace('\n', "`n").Replace('\b', '\')
            }
            if ($key -ceq $Rlocation) {
                return [System.IO.Path]::GetFullPath($target)
            }
        }
    }
    return Join-Path $env:RUNFILES_DIR $Rlocation
}

function Write-DxPesterCoverage {
    param(
        [Parameter(Mandatory)]
        $Result
    )
    if (-not $env:COVERAGE_DIR -or -not $Result.CodeCoverage) {
        return
    }
    $executed = @($Result.CodeCoverage.CommandsExecuted)
    $missed = @($Result.CodeCoverage.CommandsMissed)
    $out = [System.Collections.Generic.List[string]]::new()
    foreach ($source in Get-DxCoverageSource) {
        $path = $source.Path
        $hits = @{}
        foreach ($command in $missed | Where-Object { $_.File -eq $path }) {
            $hits[[int]$command.Line] = 0
        }
        foreach ($command in $executed | Where-Object { $_.File -eq $path }) {
            $hits[[int]$command.Line] = 1 + [int]$hits[[int]$command.Line]
        }
        $out.Add("SF:$($source.Name)")
        foreach ($line in $hits.Keys | Sort-Object) {
            $out.Add("DA:$line,$($hits[$line])")
        }
        $out.Add("LF:$($hits.Count)")
        $out.Add("LH:$(@($hits.Values | Where-Object { $_ -gt 0 }).Count)")
        $out.Add('end_of_record')
    }
    [System.IO.File]::WriteAllLines((Join-Path $env:COVERAGE_DIR 'powershell.dat'), $out)
}

Export-ModuleMember -Function Invoke-DxPester
