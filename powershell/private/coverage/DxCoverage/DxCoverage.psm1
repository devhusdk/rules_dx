$script:ReportedCases = [System.Collections.Generic.List[object]]::new()

function Invoke-DxPester {
    <#
    .SYNOPSIS
        Runs the Pester test files in -Path and exits with 1 when a test fails or no test exists.
    .DESCRIPTION
        Runs the tests whose name holds TESTBRIDGE_TEST_ONLY, and writes the JUnit report to XML_OUTPUT_FILE.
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
    Import-Module Pester -RequiredVersion 5.7.1 -Global
    $config = New-PesterConfiguration
    $config.Run.Path = $Path
    $config.Run.PassThru = $true
    $config.Output.Verbosity = 'Detailed'
    if ($env:TESTBRIDGE_TEST_ONLY) {
        $config.Filter.FullName = "*$([WildcardPattern]::Escape($env:TESTBRIDGE_TEST_ONLY))*"
    }
    $sources = @(Get-DxCoverageSource)
    if ($env:COVERAGE_DIR -and $sources.Count -gt 0) {
        $config.CodeCoverage.Enabled = $true
        $config.CodeCoverage.Path = @($sources | ForEach-Object { $_.Path })
    }
    $session = $PSCmdlet.SessionState
    # Why: Bazel fails a test that leaves this file behind, and a test that ends the process leaves it.
    $exitFile = $env:TEST_PREMATURE_EXIT_FILE
    if ($exitFile) {
        [System.IO.File]::WriteAllText($exitFile, '')
    }
    $result = $session.InvokeCommand.InvokeScript($session, [scriptblock]::Create('Invoke-Pester -Configuration $args[0]'), $config)[0]
    if ($exitFile) {
        [System.IO.File]::Delete($exitFile)
    }
    if (-not $result) {
        exit 1
    }
    Write-DxPesterCoverage -Result $result
    Write-DxPesterReport -Result $result
    if ($result.Result -eq 'Failed') {
        exit 1
    }
    if ($result.TotalCount -eq 0) {
        $target = if ($env:TEST_TARGET) { $env:TEST_TARGET } else { 'This target' }
        [Console]::Error.WriteLine("$target contains no tests. Add one, or remove the target.")
        exit 1
    }
    if ($result.NotRunCount -eq $result.TotalCount) {
        [Console]::Error.WriteLine("No test matches the test filter $($env:TESTBRIDGE_TEST_ONLY).")
    }
}

function Get-DxTestScript {
    <#
    .SYNOPSIS
        Returns the real path of a test script and whether Invoke-DxPester has to run it.
    #>
    [CmdletBinding()]
    [OutputType([pscustomobject])]
    param(
        [Parameter(Mandatory)]
        [string]$Rlocation
    )
    $path = Get-DxRunfilesPath $Rlocation
    [pscustomobject]@{ Path = $path; HoldsPesterBlocks = Test-DxPesterFile $path }
}

function Get-DxErrorOutput {
    <#
    .SYNOPSIS
        Returns the command that prints the errors of a test script, and the table where it notes an unknown command.
    .DESCRIPTION
        The command is named Out-Default, because PowerShell lets a native program write straight to
        the console only in front of a command with that name.
    #>
    [CmdletBinding()]
    [OutputType([pscustomobject])]
    param()
    $command = New-Item -Path Function: -Name Out-Default -Value {
        param(
            [Parameter(Mandatory)]
            [hashtable]$Found,
            [Parameter(ValueFromPipeline)]
            [System.Management.Automation.ErrorRecord]$ErrorRecord
        )
        begin {
            $console = { Microsoft.PowerShell.Core\Out-Default }.GetSteppablePipeline()
            $console.Begin($true)
        }
        process {
            if ($ErrorRecord.FullyQualifiedErrorId -eq 'CommandNotFoundException') {
                $Found.UnknownCommand = $true
            }
            $console.Process($_)
        }
        end {
            $console.End()
        }
    }
    [pscustomobject]@{ Command = $command; Found = @{ UnknownCommand = $false } }
}

function Watch-DxPesterRun {
    <#
    .SYNOPSIS
        Returns a table that notes, under Path, the files with a failed test or no tests that Pester runs outside Invoke-Pester.
    .DESCRIPTION
        Pester runs a file that starts with a block on its own, through its Invoke-Interactively. That ends
        only the file, so the script that dot-sourced it goes on and never learns the result.
    #>
    [CmdletBinding()]
    [OutputType([hashtable])]
    param()
    $failed = @{ Path = [System.Collections.Generic.List[string]]::new() }
    $ExecutionContext.InvokeCommand.PostCommandLookupAction = {
        param($Name, $Lookup)
        if ($Name -ne 'Invoke-Interactively' -or $Lookup.Command.ModuleName -ne 'Pester') {
            return
        }
        $found = $failed
        $Lookup.CommandScriptBlock = {
            param($ScriptName, $SessionState)
            $run = {
                Pester\Invoke-Pester -Container (Pester\New-PesterContainer -Path $args[0] -Data $args[1]) -PassThru
            }
            $parameters = $SessionState.PSVariable.GetValue('PSBoundParameters')
            $file = if ($ScriptName) { $ScriptName } else { 'A block outside a file' }
            # Why: a run can throw, exit or end the process before it returns a result.
            $found.Path.Add($file)
            $exitFile = $env:TEST_PREMATURE_EXIT_FILE
            if ($exitFile) {
                [System.IO.File]::WriteAllText($exitFile, '')
            }
            $result = $SessionState.InvokeCommand.InvokeScript($SessionState, [scriptblock]::Create($run), $ScriptName, $parameters) |
                Microsoft.PowerShell.Utility\Select-Object -Last 1
            if ($exitFile) {
                [System.IO.File]::Delete($exitFile)
            }
            if (-not $result -or $result.Result -eq 'Failed' -or $result.TotalCount -eq 0) {
                exit 1
            }
            $null = $found.Path.Remove($file)
            exit 0
        }.GetNewClosure()
    }.GetNewClosure()
    return $failed
}

function Test-DxPesterFile {
    param(
        [Parameter(Mandatory)]
        [string]$Path
    )
    $script = [System.Management.Automation.Language.Parser]::ParseFile($Path, [ref]$null, [ref]$null)
    $statements = @($script.BeginBlock, $script.ProcessBlock, $script.EndBlock) | Where-Object { $_ } | ForEach-Object { $_.Statements }
    if (-not ($statements | Where-Object { $_ -isnot [System.Management.Automation.Language.FunctionDefinitionAst] })) {
        return $true
    }
    $blocks = 'Describe', 'Context', 'It', 'BeforeDiscovery', 'BeforeAll', 'BeforeEach', 'AfterEach', 'AfterAll'
    $found = $false
    foreach ($command in $script.FindAll({ $args[0] -is [System.Management.Automation.Language.CommandAst] }, $true)) {
        $outer = @(Get-DxOuterCommand $command)
        if ($outer | Where-Object { $_ -in $blocks }) {
            continue
        }
        $name = Get-DxCommandName $command
        if ($name -in 'Invoke-Pester', 'Invoke-DxPester') {
            return $false
        }
        if ($name -in $blocks -and $outer -notcontains 'function') {
            $found = $true
        }
    }
    return $found
}

function Get-DxCommandName {
    param(
        [Parameter(Mandatory)]
        [System.Management.Automation.Language.CommandAst]$Command
    )
    return "$($Command.GetCommandName())" -replace '^Pester\\'
}

function Get-DxOuterCommand {
    param(
        [Parameter(Mandatory)]
        [System.Management.Automation.Language.Ast]$Node
    )
    for ($parent = $Node.Parent; $parent; $parent = $parent.Parent) {
        if ($parent -is [System.Management.Automation.Language.CommandAst]) {
            Get-DxCommandName $parent
        }
        elseif ($parent -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
            'function'
        }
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

function Write-DxPesterReport {
    param(
        [Parameter(Mandatory)]
        $Result
    )
    if (-not $env:XML_OUTPUT_FILE) {
        return
    }
    foreach ($case in Get-DxPesterCase -Result $Result) {
        $script:ReportedCases.Add($case)
    }
    $count = $script:ReportedCases | Group-Object -Property Status -AsHashTable -AsString
    if (-not $count) {
        $count = @{}
    }
    $xml = [System.Xml.XmlWriter]::Create($env:XML_OUTPUT_FILE, [System.Xml.XmlWriterSettings]@{ Encoding = [System.Text.UTF8Encoding]::new($false) })
    try {
        $xml.WriteStartElement('testsuites')
        $xml.WriteStartElement('testsuite')
        $xml.WriteAttributeString('name', $(if ($env:TEST_TARGET) { $env:TEST_TARGET } else { 'tests' }))
        $xml.WriteAttributeString('tests', $script:ReportedCases.Count)
        $xml.WriteAttributeString('failures', @($count['failure']).Where({ $_ }).Count)
        $xml.WriteAttributeString('errors', @($count['error']).Where({ $_ }).Count)
        $xml.WriteAttributeString('skipped', @($count['skipped']).Where({ $_ }).Count)
        foreach ($case in $script:ReportedCases) {
            $xml.WriteStartElement('testcase')
            $xml.WriteAttributeString('classname', (ConvertTo-DxXmlText $case.Class))
            $xml.WriteAttributeString('name', (ConvertTo-DxXmlText $case.Name))
            $xml.WriteAttributeString('time', $case.Duration.TotalSeconds.ToString('0.000', [cultureinfo]::InvariantCulture))
            if ($case.Status -ne 'passed') {
                $xml.WriteStartElement($case.Status)
                $xml.WriteAttributeString('message', (ConvertTo-DxXmlText $case.Message))
                $xml.WriteString((ConvertTo-DxXmlText $case.Trace))
                $xml.WriteEndElement()
            }
            $xml.WriteEndElement()
        }
        $xml.WriteEndElement()
        $xml.WriteEndElement()
    }
    finally {
        $xml.Dispose()
    }
}

function Get-DxPesterCase {
    param(
        [Parameter(Mandatory)]
        $Result
    )
    foreach ($container in $Result.FailedContainers | Where-Object { $_.ErrorRecord }) {
        ConvertTo-DxCase -Item $container -Class '' -Name (Split-Path -Leaf "$($container.Item)") -Status 'error'
    }
    foreach ($block in $Result.FailedBlocks) {
        ConvertTo-DxCase -Item $block -Class "$($block.ExpandedPath)" -Name 'BeforeAll or AfterAll' -Status 'error'
    }
    foreach ($test in $Result.Tests | Where-Object { $_.ShouldRun }) {
        $status = switch ($test.Result) {
            'Passed' { 'passed' }
            'Failed' { 'failure' }
            default { 'skipped' }
        }
        ConvertTo-DxCase -Item $test -Class "$($test.Block.ExpandedPath)" -Name $test.ExpandedName -Status $status
    }
}

function ConvertTo-DxCase {
    param(
        [Parameter(Mandatory)]
        $Item,
        [Parameter(Mandatory)]
        [AllowEmptyString()]
        [string]$Class,
        [Parameter(Mandatory)]
        [string]$Name,
        [Parameter(Mandatory)]
        [string]$Status
    )
    $message = @($Item.ErrorRecord | ForEach-Object { $_.DisplayErrorMessage }) -join "`n"
    if (-not $message -and $Status -eq 'failure') {
        $message = 'The test did not run, because a block around it failed.'
    }
    [pscustomobject]@{
        Class    = $Class
        Name     = $Name
        Status   = $Status
        Duration = $Item.Duration
        Message  = $message
        Trace    = @($Item.ErrorRecord | ForEach-Object { $_.DisplayStackTrace }) -join "`n"
    }
}

function ConvertTo-DxXmlText {
    param(
        [AllowEmptyString()]
        [string]$Text
    )
    return $Text -replace '[^\t\n\r\x20-\uFFFD]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]', [char]0xFFFD
}

Export-ModuleMember -Function Get-DxErrorOutput, Get-DxTestScript, Invoke-DxPester, Watch-DxPesterRun
