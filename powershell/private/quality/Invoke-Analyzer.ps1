using namespace System.Management.Automation.Language

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Initialize-ModuleSearchPath {
    $separator = [System.IO.Path]::PathSeparator
    $analyzer = Get-Module -ListAvailable -Name PSScriptAnalyzer | Sort-Object -Property Version -Descending | Select-Object -First 1
    if (-not $analyzer) {
        throw 'PSScriptAnalyzer is not on the declared module path'
    }
    $roots = [System.Collections.Generic.List[string]]::new()
    $roots.Add((Split-Path -Parent (Split-Path -Parent $analyzer.Path)))
    if ($env:DX_PWSH_MODULE_ROOTS_FILE) {
        [string[]]$listed = @([System.IO.File]::ReadAllLines([System.IO.Path]::GetFullPath($env:DX_PWSH_MODULE_ROOTS_FILE)) | Where-Object { $_ })
        [System.Array]::Sort($listed, [System.StringComparer]::Ordinal)
        foreach ($root in $listed) {
            $roots.Add([System.IO.Path]::GetFullPath($root))
        }
    }
    $roots.Add((Join-Path $PSHOME 'Modules'))
    $env:PSModulePath = $roots -join $separator
    $env:PATH = (Join-Path $PSScriptRoot 'commands') + $separator + $env:PATH
    $global:PSModuleAutoLoadingPreference = 'None'
    return $analyzer.Version.ToString()
}

$FormatterRules = @(
    'PSPlaceCloseBrace',
    'PSPlaceOpenBrace',
    'PSUseConsistentWhitespace',
    'PSUseConsistentIndentation',
    'PSAlignAssignmentStatement',
    'PSUseCorrectCasing',
    'PSAvoidUsingCmdletAliases',
    'PSAvoidUsingDoubleQuotesForConstantString',
    'PSAvoidSemicolonsAsLineTerminators',
    'PSAvoidExclaimOperator',
    'PSAvoidTrailingWhitespace'
)

function Assert-FormatterSetting {
    param(
        [string]$Settings
    )
    if (-not $Settings) {
        return
    }
    $table = Import-PowerShellDataFile -LiteralPath $Settings
    $rules = $table['Rules']
    $named = @()
    if ($rules -is [System.Collections.IDictionary]) {
        $named = @($rules.Keys | Where-Object { $FormatterRules -contains [string]$_ })
    }
    if ($named.Count -eq 0) {
        throw "$Settings configures no formatter rule; add one of $($FormatterRules -join ', ') under Rules with Enable = `$true, or remove the file, or the dx_tool_config that names it, to format with the config dx uses without it"
    }
}

$UnloadedTypeErrors = @('CustomAttributeTypeNotFound', 'ModuleNotFoundDuringParse', 'TypeNotFound')

function Format-One {
    param(
        [string]$Path,
        [string]$Settings,
        [bool]$Write
    )
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $bom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $offset = if ($bom) { 3 } else { 0 }
    $strict = [System.Text.UTF8Encoding]::new($false, $true)
    try {
        $source = $strict.GetString($bytes, $offset, $bytes.Length - $offset)
    }
    catch {
        return [ordered]@{ path = $Path; parse_errors = @([ordered]@{ line = 1; column = 1; message = 'file is not valid UTF-8' }) }
    }
    $tokens = $null
    $errors = $null
    [void][System.Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$errors)
    $errors = @($errors | Where-Object { $_.ErrorId -notin $UnloadedTypeErrors })
    if ($errors.Count -gt 0) {
        return [ordered]@{
            path         = $Path
            parse_errors = @($errors | ForEach-Object {
                    [ordered]@{
                        line    = [int]$_.Extent.StartLineNumber
                        column  = [int]$_.Extent.StartColumnNumber
                        message = [string]$_.Message
                    }
                })
        }
    }
    if ($source.Length -eq 0) {
        return [ordered]@{ path = $Path; formatted = $true }
    }
    $arguments = @{ ScriptDefinition = $source }
    if ($Settings) {
        $arguments.Settings = $Settings
    }
    $formatted = [string](Invoke-Formatter @arguments)
    $crlf = $false
    $first = $source.IndexOf("`n")
    if ($first -gt 0 -and $source[$first - 1] -eq "`r") {
        $crlf = $true
    }
    $formatted = $formatted.Replace("`r`n", "`n")
    if ($crlf) {
        $formatted = $formatted.Replace("`n", "`r`n")
    }
    $same = [string]::Equals($formatted, $source, [System.StringComparison]::Ordinal)
    if ($Write -and -not $same) {
        $body = [System.Text.UTF8Encoding]::new($bom, $true)
        $directory = [System.IO.Path]::GetDirectoryName([System.IO.Path]::GetFullPath($Path))
        $temp = Join-Path $directory ('.' + [System.IO.Path]::GetFileName($Path) + '.' + [guid]::NewGuid().ToString('N') + '.tmp')
        try {
            [System.IO.File]::WriteAllText($temp, $formatted, $body)
            [System.IO.File]::Move($temp, $Path, $true)
        }
        finally {
            if (Test-Path -LiteralPath $temp) {
                Remove-Item -LiteralPath $temp -Force
            }
        }
    }
    return [ordered]@{ path = $Path; formatted = $same }
}

function Format-FileList {
    param(
        $Paths,
        [string]$Settings,
        [bool]$Write,
        [string]$Version
    )
    Assert-FormatterSetting $Settings
    $failed = $false
    $files = foreach ($path in $Paths) {
        $entry = Format-One -Path $path -Settings $Settings -Write $Write
        if ($entry.Contains('parse_errors')) {
            $failed = $true
        }
        $entry
    }
    return @{ Failed = $failed; Report = [ordered]@{ analyzer = $Version; files = @($files) } }
}

$ParameterMetadataRules = @(
    'PSUseCorrectCasing',
    'PSUseCmdletCorrectly',
    'PSProvideCommentHelp',
    'PSReservedCmdletChar'
)

function Get-LintPass {
    param(
        [string]$Settings
    )
    $table = @{}
    if ($Settings) {
        $table = Import-PowerShellDataFile -LiteralPath $Settings
    }
    $include = @($table['IncludeRules'] | Where-Object { $_ })
    $exclude = @($table['ExcludeRules'] | Where-Object { $_ })
    $shared = $table.Clone()
    $shared['ExcludeRules'] = [string[]]($exclude + $ParameterMetadataRules)
    $passes = [System.Collections.Generic.List[hashtable]]::new()
    $passes.Add($shared)
    foreach ($rule in $ParameterMetadataRules) {
        $included = $include.Count -eq 0 -or @($include | Where-Object { $rule -like $_ }).Count -gt 0
        $excluded = @($exclude | Where-Object { $rule -like $_ }).Count -gt 0
        if ($included -and -not $excluded) {
            $alone = $table.Clone()
            $alone['IncludeRules'] = @($rule)
            $alone.Remove('ExcludeRules')
            $passes.Add($alone)
        }
    }
    return , $passes
}

$PesterBlocks = @('AfterAll', 'BeforeAll', 'BeforeDiscovery', 'Context', 'Describe', 'InModuleScope')

function Get-SoleCommand {
    param(
        $Statement
    )
    if ($Statement -is [PipelineAst] -and $Statement.PipelineElements.Count -eq 1 -and $Statement.PipelineElements[0] -is [CommandAst]) {
        return $Statement.PipelineElements[0]
    }
}

function Find-CommandArgument {
    param(
        [CommandAst]$Command,
        [string[]]$Name
    )
    $elements = $Command.CommandElements
    for ($i = 1; $i -lt $elements.Count; $i++) {
        $element = $elements[$i]
        if ($element -isnot [CommandParameterAst] -or $Name -notcontains $element.ParameterName) {
            continue
        }
        $value = $element.Argument
        if ($null -eq $value -and $i + 1 -lt $elements.Count) {
            $value = $elements[$i + 1]
        }
        if ($null -ne $value) {
            return @{ Extent = $element.Extent; Text = $value.Extent.Text.Trim([char[]]@("'", '"')) }
        }
    }
}

function Test-StrictMode {
    param(
        $Statement
    )
    $command = Get-SoleCommand $Statement
    if ($null -eq $command -or $command.GetCommandName() -ne 'Set-StrictMode') {
        return $false
    }
    $version = Find-CommandArgument -Command $command -Name 'Version'
    return $null -ne $version -and $version.Text -in '3', '3.0', 'Latest'
}

function Test-StopPreference {
    param(
        $Statement
    )
    if ($Statement -isnot [AssignmentStatementAst] -or $Statement.Operator -ne 'Equals' -or $Statement.Left.Extent.Text -ne '$ErrorActionPreference') {
        return $false
    }
    return $Statement.Right.Extent.Text.Trim([char[]]@("'", '"')) -eq 'Stop'
}

function Test-Definition {
    param(
        $Statement
    )
    if ($Statement -is [FunctionDefinitionAst] -or $Statement -is [TypeDefinitionAst]) {
        return $true
    }
    $command = Get-SoleCommand $Statement
    return $null -ne $command -and $PesterBlocks -contains $command.GetCommandName()
}

function Find-MissingPreamble {
    param(
        [ScriptBlockAst]$Script
    )
    $statements = foreach ($block in $Script.BeginBlock, $Script.ProcessBlock, $Script.EndBlock) {
        if ($null -ne $block) {
            $block.Statements
        }
    }
    $body = @($statements | Where-Object { $null -ne $_ -and -not (Test-Definition $_) })
    $strict = $false
    $stop = $false
    foreach ($statement in $body) {
        if (Test-StrictMode $statement) {
            $strict = $true
        }
        elseif (Test-StopPreference $statement) {
            $stop = $true
        }
        else {
            break
        }
    }
    if ($body.Count -gt 0 -and -not ($strict -and $stop)) {
        return $body[0].Extent
    }
}

function Get-ReasonedLine {
    param(
        [Token[]]$Tokens
    )
    $lines = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($token in $Tokens) {
        if ($token.Kind -ne 'Comment' -or -not $token.Text.Trim([char[]]'<#> ')) {
            continue
        }
        $extent = $token.Extent
        [void]$lines.Add($extent.StartLineNumber)
        if (-not $extent.StartScriptPosition.Line.Substring(0, $extent.StartColumnNumber - 1).Trim()) {
            [void]$lines.Add($extent.EndLineNumber + 1)
        }
    }
    return , $lines
}

function ConvertTo-GuardFinding {
    param(
        [string]$Rule,
        [IScriptExtent]$Extent,
        [string]$Message
    )
    return [ordered]@{
        rule     = "guard/$Rule"
        severity = 'Error'
        line     = [int]$Extent.StartLineNumber
        column   = [int]$Extent.StartColumnNumber
        message  = $Message
    }
}

function Get-GuardFinding {
    param(
        [string]$Path
    )
    $tokens = $null
    $errors = $null
    $script = [Parser]::ParseFile([System.IO.Path]::GetFullPath($Path), [ref]$tokens, [ref]$errors)
    if (@($errors | Where-Object { $_.ErrorId -notin $UnloadedTypeErrors }).Count -gt 0) {
        return
    }
    if ([System.IO.Path]::GetExtension($Path) -eq '.ps1') {
        $extent = Find-MissingPreamble $script
        if ($null -ne $extent) {
            ConvertTo-GuardFinding -Rule 'script_preamble' -Extent $extent -Message 'start the script with `Set-StrictMode -Version Latest` and `$ErrorActionPreference = ''Stop''`'
        }
    }
    $reasoned = Get-ReasonedLine $tokens
    foreach ($node in $script.FindAll({ $args[0] -is [CommandAst] -or $args[0] -is [AttributeAst] }, $true)) {
        if ($node -is [AttributeAst]) {
            if ($node.TypeName.Name -notmatch '(^|\.)SuppressMessage(Attribute)?$') {
                continue
            }
            $reasons = @($node.NamedArguments | Where-Object { $_.ArgumentName -eq 'Justification' -and $_.Argument.Extent.Text.Trim([char[]]@("'", '"', ' ')) })
            if ($reasons.Count -eq 0) {
                ConvertTo-GuardFinding -Rule 'reasonless_suppression' -Extent $node.Extent -Message 'a `SuppressMessageAttribute` needs a reason: add `Justification = ''<why>''`'
            }
            continue
        }
        $action = Find-CommandArgument -Command $node -Name 'ErrorAction', 'ea'
        if ($null -eq $action -or $action.Text -notin 'SilentlyContinue', 'Ignore') {
            continue
        }
        if (-not ($reasoned.Contains($node.Extent.StartLineNumber) -or $reasoned.Contains($action.Extent.StartLineNumber))) {
            ConvertTo-GuardFinding -Rule 'silenced_error' -Extent $action.Extent -Message "``-ErrorAction $($action.Text)`` hides errors: say why in a comment on the same line or the line above"
        }
    }
}

function Main {
    $settings = $null
    $mode = 'lint'
    $paths = [System.Collections.Generic.List[string]]::new()
    for ($i = 0; $i -lt $args.Count; $i++) {
        if ($args[$i] -eq '--settings') {
            $i++
            $settings = [string]$args[$i]
        }
        elseif ($paths.Count -eq 0 -and $args[$i] -eq '--format-check') {
            $mode = 'check'
        }
        elseif ($paths.Count -eq 0 -and $args[$i] -eq '--format-write') {
            $mode = 'write'
        }
        else {
            $paths.Add([string]$args[$i])
        }
    }
    try {
        $version = Initialize-ModuleSearchPath
        Import-Module Microsoft.PowerShell.Utility, Microsoft.PowerShell.Management -ErrorAction Stop
        Import-Module PSScriptAnalyzer -RequiredVersion $version -ErrorAction Stop
        if ($settings) {
            $known = @(Get-ScriptAnalyzerRule | ForEach-Object { $_.RuleName })
            $table = Import-PowerShellDataFile -LiteralPath $settings
            $custom = @($table['CustomRulePath'] | Where-Object { $_ })
            if ($custom.Count -gt 0) {
                $recurse = [bool]$table['RecurseCustomRulePath']
                foreach ($rule in @(Get-ScriptAnalyzerRule -CustomRulePath $custom -RecurseCustomRulePath:$recurse)) {
                    $known += [string]$rule.RuleName
                    $known += [string]$rule.RuleName.Split('\')[-1]
                }
            }
            foreach ($key in 'IncludeRules', 'ExcludeRules') {
                foreach ($name in @($table[$key])) {
                    if ($name -and -not [WildcardPattern]::ContainsWildcardCharacters($name) -and $known -notcontains $name) {
                        throw "$key names the unknown rule $name"
                    }
                }
            }
        }
        if ($mode -ne 'lint') {
            $report = Format-FileList -Paths $paths -Settings $settings -Write ($mode -eq 'write') -Version $version
            [Console]::Out.Write((ConvertTo-Json -InputObject $report.Report -Depth 6 -Compress))
            [Console]::Out.Flush()
            if ($report.Failed -and $mode -eq 'write') {
                $script:WriteFailed = $true
            }
            return
        }
        $passes = Get-LintPass $settings
        $files = foreach ($path in $paths) {
            $found = @(foreach ($pass in $passes) {
                    Invoke-ScriptAnalyzer -Path ([WildcardPattern]::Escape($path)) -Settings $pass |
                        Where-Object { $_.RuleName -notin $UnloadedTypeErrors -and ($pass -eq $passes[0] -or $_.Severity -ne 'ParseError') }
                })
            [ordered]@{
                path        = $path
                diagnostics = @($found | ForEach-Object {
                        [ordered]@{
                            rule     = [string]$_.RuleName
                            severity = $_.Severity.ToString()
                            line     = [int]$_.Line
                            column   = [int]$_.Column
                            message  = [string]$_.Message
                        }
                    }) + @(Get-GuardFinding $path)
            }
        }
        $report = [ordered]@{ analyzer = $version; files = @($files) }
        [Console]::Out.Write((ConvertTo-Json -InputObject $report -Depth 6 -Compress))
        [Console]::Out.Flush()
    }
    catch {
        $failure = [ordered]@{ error = [string]$_.Exception.Message }
        [Console]::Out.Write((ConvertTo-Json -InputObject $failure -Compress))
        [Console]::Out.Flush()
        $script:AnalyzerFailed = $true
    }
}

$script:AnalyzerFailed = $false
$script:WriteFailed = $false
Main @args
if ($script:AnalyzerFailed) {
    exit 70
}
if ($script:WriteFailed) {
    throw 'psscriptanalyzer format left a file unwritten; see the report'
}
